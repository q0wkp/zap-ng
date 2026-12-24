// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A call of a plugin while it runs: whether it still shows signs of life, and stopping it.

use std::sync::Arc;
use std::time::Duration;

use instant::Instant;
use tokio::sync::watch;

/// How long a plugin may show no sign of life before it counts as not responding.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// How long a stop waits, at most, for a plugin that asked not to be stopped just now.
const HOLD_LIMIT: Duration = Duration::from_secs(10);

/// How a call is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Running,
    /// No sign of life for [`PATIENCE`]: no line for the log and no other call of the host. It
    /// may still be working, and goes back to running at its next sign.
    NotResponding,
    Ended,
}

/// The error of a call that was stopped with [`Run::stop`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the plugin was stopped")
    }
}

impl std::error::Error for Stopped {}

/// The error of a call that took more memory than [`Run::limit_memory`] gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverMemoryLimit;

impl std::fmt::Display for OverMemoryLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the plugin went over its memory limit")
    }
}

impl std::error::Error for OverMemoryLimit {}

struct Progress {
    last_sign: Instant,
    signs: u64,
    /// The sign at which the call is stopped, for tests.
    stop_at_sign: Option<u64>,
    /// How many things the call waits for that are not the plugin's doing.
    waiting: usize,
    stop_requested: bool,
    /// The plugin is in the middle of what must be done whole.
    held: bool,
    ended: bool,
    /// In bytes; `None` for no limit.
    memory_limit: Option<usize>,
    /// The most memory the plugin had at any time, in bytes.
    peak_memory: usize,
    /// The call is stopped because it took more than `memory_limit`.
    over_memory_limit: bool,
}

/// One call of a plugin, shared by whoever makes it and whoever watches it. A clone is the same
/// call. There is no time limit: a call ends by itself or with [`Self::stop`].
#[derive(Clone)]
pub struct Run {
    progress: Arc<watch::Sender<Progress>>,
    patience: Duration,
}

impl Default for Run {
    fn default() -> Self {
        Self::with_patience(PATIENCE)
    }
}

impl Run {
    /// A call that counts as not responding after `patience` without a sign of life.
    pub fn with_patience(patience: Duration) -> Self {
        let (progress, _) = watch::channel(Progress {
            last_sign: Instant::now(),
            signs: 0,
            stop_at_sign: None,
            waiting: 0,
            stop_requested: false,
            held: false,
            ended: false,
            memory_limit: None,
            peak_memory: 0,
            over_memory_limit: false,
        });
        Self {
            progress: Arc::new(progress),
            patience,
        }
    }

    pub fn state(&self) -> RunState {
        let progress = self.progress.borrow();
        if progress.ended {
            RunState::Ended
        } else if progress.waiting == 0 && progress.last_sign.elapsed() >= self.patience {
            RunState::NotResponding
        } else {
            RunState::Running
        }
    }

    /// Stops the call at once, whatever the plugin is doing; it then fails with [`Stopped`]. Only
    /// a step the plugin asked to finish whole is let finish, for a few seconds.
    pub fn stop(&self) {
        self.progress
            .send_modify(|progress| progress.stop_requested = true);
    }

    pub fn is_stop_requested(&self) -> bool {
        self.progress.borrow().stop_requested
    }

    /// Stops the call at its `sign`th sign of life, so that a test can stop it at every point.
    #[doc(hidden)]
    pub fn stop_at_sign(&self, sign: u64) {
        self.progress
            .send_modify(|progress| progress.stop_at_sign = Some(sign));
    }

    /// Stops the call, which then fails with [`OverMemoryLimit`], once the plugin has more than
    /// `bytes` of memory. To be set before the call is made; `None` is no limit.
    pub fn limit_memory(&self, bytes: Option<usize>) {
        self.progress
            .send_modify(|progress| progress.memory_limit = bytes);
    }

    /// The most memory the plugin had at any time, in bytes.
    pub fn peak_memory(&self) -> usize {
        self.progress.borrow().peak_memory
    }

    pub fn is_over_memory_limit(&self) -> bool {
        self.progress.borrow().over_memory_limit
    }

    /// Notes that the plugin is about to have `bytes` of memory. Fails when that is over its
    /// limit, except in the middle of what must be done whole: the call is then stopped after it.
    pub(crate) fn note_memory(&self, bytes: usize) -> Result<(), OverMemoryLimit> {
        let mut refused = false;
        self.progress.send_modify(|progress| {
            if progress.memory_limit.is_some_and(|limit| bytes > limit) {
                // Whoever stopped it first is the reason.
                progress.over_memory_limit |= !progress.stop_requested;
                progress.stop_requested = true;
                refused = !progress.held;
            }
            if !refused {
                progress.peak_memory = progress.peak_memory.max(bytes);
            }
        });
        if refused {
            Err(OverMemoryLimit)
        } else {
            Ok(())
        }
    }

    /// Notes that the plugin did something the host can see.
    pub(crate) fn note_sign(&self) {
        self.progress.send_if_modified(|progress| {
            progress.last_sign = Instant::now();
            progress.signs += 1;
            let stops = progress.stop_at_sign == Some(progress.signs);
            progress.stop_requested |= stops;
            stops
        });
    }

    /// While the returned value lives the call waits for something that is not the plugin's
    /// doing, and never counts as not responding.
    pub(crate) fn wait(&self) -> Waiting {
        self.progress.send_modify(|progress| progress.waiting += 1);
        Waiting(self.clone())
    }

    /// Has a stop wait until the plugin is done with what it does now, or no longer.
    pub(crate) fn hold(&self, held: bool) {
        self.progress.send_modify(|progress| progress.held = held);
    }

    /// Returns once the call is to be stopped.
    pub(crate) async fn stopped(&self) {
        let mut progress = self.progress.subscribe();
        // The sender lives as long as `self`, so waiting for a value can't fail.
        let _ = progress.wait_for(|progress| progress.stop_requested).await;
        let _ =
            tokio::time::timeout(HOLD_LIMIT, progress.wait_for(|progress| !progress.held)).await;
    }

    /// Notes that the call was done before it could be stopped.
    pub(crate) fn succeeded(&self) {
        self.progress
            .send_modify(|progress| progress.over_memory_limit = false);
    }

    /// Marks the call as ended.
    pub fn end(&self) {
        self.progress.send_modify(|progress| progress.ended = true);
    }
}

/// See [`Run::wait`].
pub(crate) struct Waiting(Run);

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.progress.send_modify(|progress| {
            progress.waiting -= 1;
            // The time spent waiting is not held against the plugin.
            progress.last_sign = Instant::now();
        });
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
