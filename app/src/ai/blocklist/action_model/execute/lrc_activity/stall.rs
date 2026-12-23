// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Notices that a command the agent waits on until completion is not going to finish by itself.
//!
//! A command run with `wait_until_completion` hands the agent nothing until it exits, so a
//! program that waits for input (a prompt, a pager, a full-screen program) would leave the agent
//! idle for the whole wait. While it waits, the executor looks at the command every
//! [`StallPolicy::check_interval`] and feeds a [`StallDetector`] what it saw; once the detector
//! reports a stall, the agent gets a snapshot of the still-running command and decides what to do
//! with it.
//!
//! The signs of a stall:
//! - the alternate screen has been active for [`StallPolicy::alt_screen_grace`]: a full-screen
//!   program only exits when someone quits it;
//! - the command has been quiet for [`StallPolicy::quiet_period`]: its output did not change and,
//!   where the liveness signals of [`LrcActivityMonitor`] are collected, its process tree showed
//!   no activity either. A silent command that keeps a CPU busy (a compile step) is not quiet.

use std::time::Duration;

use instant::Instant;
use warp_terminal::model::BlockId;

use super::LrcActivityMonitor;
use crate::terminal::TerminalModel;
use crate::terminal::model::block::{
    Block, BlockState, CURSOR_MARKER, formatted_terminal_contents_for_input,
};

/// How much of the end of the output is compared between checks.
const OBSERVED_OUTPUT_LINES: usize = 50;

/// When a command the agent waits on until completion is handed back as a snapshot.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct StallPolicy {
    /// How often the command is looked at.
    pub check_interval: Duration,
    /// How long the alternate screen may stay active. Long enough for a command that only
    /// passes through it.
    pub alt_screen_grace: Duration,
    /// How long the command may show neither new output nor process activity.
    pub quiet_period: Duration,
    /// The longest wait, whatever the command does.
    pub max_wait: Duration,
}

impl StallPolicy {
    pub const fn capped_at(max_wait: Duration) -> Self {
        Self {
            check_interval: Duration::from_secs(2),
            alt_screen_grace: Duration::from_secs(5),
            quiet_period: Duration::from_secs(60),
            max_wait,
        }
    }
}

/// What one check saw of the command.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct StallObservation {
    /// The end of what the command has printed.
    pub output: String,
    pub is_alt_screen_active: bool,
    /// How long the command's process tree has shown no activity; `None` where that is not
    /// known (a remote session, the first seconds of a command).
    pub process_idle: Option<Duration>,
}

impl StallObservation {
    /// Reads the command's state. Called with the terminal model locked.
    pub fn of(model: &TerminalModel, block: &Block, monitor: &LrcActivityMonitor) -> Self {
        // Before preexec the shell echoes into the command grid, where a continuation prompt
        // (`dquote>`) also shows up.
        let grid = if block.state() == BlockState::BeforeExecution {
            block.prompt_and_command_grid().grid_handler()
        } else {
            block.output_grid().grid_handler()
        };
        Self {
            output: formatted_terminal_contents_for_input(
                grid,
                Some(OBSERVED_OUTPUT_LINES),
                CURSOR_MARKER,
            ),
            is_alt_screen_active: model.is_alt_screen_active(),
            process_idle: monitor.idle_time(block.id()),
        }
    }
}

#[derive(Debug)]
pub struct StallDetector {
    policy: StallPolicy,
    last_output: Option<String>,
    last_output_change: Instant,
    alt_screen_since: Option<Instant>,
}

impl StallDetector {
    pub fn new(policy: StallPolicy, now: Instant) -> Self {
        Self {
            policy,
            last_output: None,
            last_output_change: now,
            alt_screen_since: None,
        }
    }

    /// Takes in one observation and says whether the command has stalled.
    pub fn has_stalled(&mut self, observation: StallObservation, now: Instant) -> bool {
        if self.last_output.as_ref() != Some(&observation.output) {
            self.last_output = Some(observation.output);
            self.last_output_change = now;
        }

        if observation.is_alt_screen_active {
            let since = *self.alt_screen_since.get_or_insert(now);
            return now.saturating_duration_since(since) >= self.policy.alt_screen_grace;
        }
        self.alt_screen_since = None;

        let output_quiet = now.saturating_duration_since(self.last_output_change);
        let quiet = match observation.process_idle {
            Some(process_idle) => output_quiet.min(process_idle),
            None => output_quiet,
        };
        quiet >= self.policy.quiet_period
    }
}

impl LrcActivityMonitor {
    /// How long the process tree of `block_id` has shown no activity, registering the command
    /// for sampling on first sight. Unlike [`Self::report`] it leaves the figures of the next
    /// report untouched, so it can be asked while a wait is still going on.
    ///
    /// `None` when monitoring is disabled for this terminal or the sampler has not observed the
    /// command yet. Called while the terminal model lock is held, as [`Self::report`] is.
    pub fn idle_time(&self, block_id: &BlockId) -> Option<Duration> {
        let now = Instant::now();
        let mut state = self.state.lock();
        if !state.monitoring_enabled {
            return None;
        }
        let activity = state
            .blocks
            .entry(block_id.clone())
            .or_insert_with(|| super::BlockActivity::new(now));
        activity
            .process
            .sampled
            .then(|| now.saturating_duration_since(activity.last_activity))
    }
}

#[cfg(test)]
#[path = "stall_tests.rs"]
mod tests;
