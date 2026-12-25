// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A call of a plugin while it runs: whether it still shows signs of life, and stopping it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use instant::Instant;
use tokio::sync::watch;

use crate::run_lines::RunLines;

/// How long a plugin may show no sign of life before it counts as not responding.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// How long a stop waits, at most, for a plugin that asked not to be stopped just now.
const HOLD_LIMIT: Duration = Duration::from_secs(10);

/// The most a bar shows of a call that has not ended: whatever the plugin says, there is still
/// something to do.
const MOST_WHILE_RUNNING: f32 = 0.99;

/// The longest name of a step, in characters.
const STEP_LENGTH: usize = 80;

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

/// How far a call is, as the plugin says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// Between 0 and 1, never less than before and never quite 1; `None` while there is no figure.
    pub fraction: Option<f32>,
    /// What the plugin does now, by the name the manifest has a text for.
    pub step: String,
}

struct Status {
    started: Instant,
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
    /// `None` until the plugin says something of it.
    progress: Option<Progress>,
    /// The plugin crashed, and not only as it was stopped.
    has_crashed: bool,
    /// The call ended because it was stopped.
    was_stopped: bool,
}

/// One call of a plugin, shared by whoever makes it and whoever watches it. A clone is the same
/// call. There is no time limit: a call ends by itself or with [`Self::stop`].
#[derive(Clone)]
pub struct Run {
    status: Arc<watch::Sender<Status>>,
    lines: Arc<Mutex<RunLines>>,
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
        let (status, _) = watch::channel(Status {
            started: Instant::now(),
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
            progress: None,
            has_crashed: false,
            was_stopped: false,
        });
        Self {
            status: Arc::new(status),
            lines: Arc::default(),
            patience,
        }
    }

    pub fn state(&self) -> RunState {
        let status = self.status.borrow();
        if status.ended {
            RunState::Ended
        } else if status.waiting == 0 && status.last_sign.elapsed() >= self.patience {
            RunState::NotResponding
        } else {
            RunState::Running
        }
    }

    /// Stops the call at once, whatever the plugin is doing; it then fails with [`Stopped`]. Only
    /// a step the plugin asked to finish whole is let finish, for a few seconds.
    pub fn stop(&self) {
        let mut is_news = false;
        self.status.send_modify(|status| {
            is_news = !status.stop_requested;
            status.stop_requested = true;
        });
        if is_news {
            self.keep_line("HOST", "asked to stop");
        }
    }

    pub fn is_stop_requested(&self) -> bool {
        self.status.borrow().stop_requested
    }

    /// Stops the call at its `sign`th sign of life, so that a test can stop it at every point.
    #[doc(hidden)]
    pub fn stop_at_sign(&self, sign: u64) {
        self.status
            .send_modify(|status| status.stop_at_sign = Some(sign));
    }

    /// Stops the call, which then fails with [`OverMemoryLimit`], once the plugin has more than
    /// `bytes` of memory. To be set before the call is made; `None` is no limit.
    pub fn limit_memory(&self, bytes: Option<usize>) {
        self.status
            .send_modify(|status| status.memory_limit = bytes);
    }

    /// The most memory the plugin had at any time, in bytes.
    pub fn peak_memory(&self) -> usize {
        self.status.borrow().peak_memory
    }

    pub fn is_over_memory_limit(&self) -> bool {
        self.status.borrow().over_memory_limit
    }

    /// Notes that the plugin is about to have `bytes` of memory. Fails when that is over its
    /// limit, except in the middle of what must be done whole: the call is then stopped after it.
    pub(crate) fn note_memory(&self, bytes: usize) -> Result<(), OverMemoryLimit> {
        let mut refused = false;
        self.status.send_modify(|status| {
            if status.memory_limit.is_some_and(|limit| bytes > limit) {
                // Whoever stopped it first is the reason.
                status.over_memory_limit |= !status.stop_requested;
                status.stop_requested = true;
                refused = !status.held;
            }
            if !refused {
                status.peak_memory = status.peak_memory.max(bytes);
            }
        });
        if refused {
            Err(OverMemoryLimit)
        } else {
            Ok(())
        }
    }

    /// How long the call has been going.
    pub fn elapsed(&self) -> Duration {
        self.status.borrow().started.elapsed()
    }

    /// How long ago the plugin's last sign of life was.
    pub fn silent_for(&self) -> Duration {
        self.status.borrow().last_sign.elapsed()
    }

    /// How far the call is; `None` for a plugin that has not said.
    pub fn progress(&self) -> Option<Progress> {
        self.status.borrow().progress.clone()
    }

    /// Notes how far the plugin says it is, which only the host does, as with the other notes
    /// here; tests take its place. It is `done` of `total`, which is 0 where it can't tell.
    #[doc(hidden)]
    pub fn note_progress(&self, done: u64, total: u64, step: &str) {
        self.note_sign();
        // It is shown on one line.
        let mut step: String = step.chars().take(STEP_LENGTH).collect();
        step = step.replace(char::is_control, " ");
        if self.lines().holds_secret(&step) {
            step.clear();
        }
        let fraction =
            (total > 0).then(|| (done as f64 / total as f64).min(MOST_WHILE_RUNNING.into()) as f32);
        let mut is_new_step = false;
        self.status.send_if_modified(|status| {
            let progress = status.progress.get_or_insert_default();
            // None is less than any figure.
            if fraction > progress.fraction {
                progress.fraction = fraction;
            }
            is_new_step = progress.step != step;
            progress.step.clone_from(&step);
            false
        });
        if is_new_step {
            self.keep_line("HOST", &format!("step {step}: {done} of {total}"));
        }
    }

    /// The newest lines of the call, each with when it was written, for whoever looks for what
    /// went wrong: what the plugin logged, whatever ZapNG's own log takes, what it wrote to its
    /// standard error, and what the host did with it. They hold nothing the keychain gave or took.
    pub fn lines(&self) -> MutexGuard<'_, RunLines> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[doc(hidden)]
    pub fn keep_line(&self, from: &str, text: &str) {
        let at = self.elapsed();
        self.lines().push(at, from, text);
    }

    /// Notes something that must not get into [`Self::lines`].
    #[doc(hidden)]
    pub fn keep_out(&self, secret: &str) {
        self.lines().keep_out(secret);
    }

    /// Notes that the plugin crashed.
    #[doc(hidden)]
    pub fn note_crash(&self) {
        self.status
            .send_modify(|status| status.has_crashed = !status.stop_requested);
    }

    /// Whether the plugin crashed, and not only as it was stopped. Why is the last of its lines.
    pub fn has_crashed(&self) -> bool {
        self.status.borrow().has_crashed
    }

    /// Notes that the call failed because it was stopped.
    #[doc(hidden)]
    pub fn note_stopped(&self) {
        self.status.send_modify(|status| status.was_stopped = true);
    }

    /// Whether the call failed because it was stopped, not only asked to stop as it finished.
    pub fn was_stopped(&self) -> bool {
        self.status.borrow().was_stopped
    }

    /// Notes that the plugin did something the host can see.
    #[doc(hidden)]
    pub fn note_sign(&self) {
        self.status.send_if_modified(|status| {
            status.last_sign = Instant::now();
            status.signs += 1;
            let stops = status.stop_at_sign == Some(status.signs);
            status.stop_requested |= stops;
            stops
        });
    }

    /// While the returned value lives the call waits for something that is not the plugin's
    /// doing, and never counts as not responding.
    pub(crate) fn wait(&self) -> Waiting {
        self.status.send_modify(|status| status.waiting += 1);
        Waiting(self.clone())
    }

    /// Has a stop wait until the plugin is done with what it does now, or no longer.
    pub(crate) fn hold(&self, held: bool) {
        self.status.send_modify(|status| status.held = held);
    }

    /// Returns once the call is to be stopped.
    pub(crate) async fn stopped(&self) {
        let mut status = self.status.subscribe();
        // The sender lives as long as `self`, so waiting for a value can't fail.
        let _ = status.wait_for(|status| status.stop_requested).await;
        let _ = tokio::time::timeout(HOLD_LIMIT, status.wait_for(|status| !status.held)).await;
    }

    /// Notes that the call was done before it could be stopped.
    pub(crate) fn succeeded(&self) {
        self.status
            .send_modify(|status| status.over_memory_limit = false);
    }

    /// Marks the call as ended.
    pub fn end(&self) {
        self.status.send_modify(|status| status.ended = true);
    }
}

/// See [`Run::wait`].
pub(crate) struct Waiting(Run);

impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.status.send_modify(|status| {
            status.waiting -= 1;
            // The time spent waiting is not held against the plugin.
            status.last_sign = Instant::now();
        });
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
