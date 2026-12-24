// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The way of a new tab to a zmx session of a further host: once the tab's own ssh has logged
//! in, the `ssh` lines that lead to that host run one after the other, each in the shell the
//! one before logged in to, and the attach runs in the last one's. Nothing runs in any other
//! shell: a line whose `ssh` ended, or whose host gives its shell no input of ZapNG's, ends
//! the way there.

use std::collections::VecDeque;

use warp_core::SessionId;
use zap_ng_ssh_manager::profiles::zmx_reattach_line;

/// The shell that waits at its prompt in the tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellAtPrompt {
    /// The SSH session it is or runs in.
    pub login: SessionId,
    /// Whether it is on that session's host, as the user it logged in as.
    pub is_of_login: bool,
    /// The line that started that session, and the SSH session that line ran in; `None` for the
    /// tab's own.
    pub reached_by: Option<(String, SessionId)>,
}

/// What is to be done at a prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing: the prompt is not the one waited for.
    Wait,
    /// Run this line in the shell at the prompt; the way goes on from there.
    Run(String),
    /// Run this line, the last one.
    Attach(String),
    /// Nothing any more: the last line's `ssh` ended without a shell on its host.
    GiveUp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayToFurtherHost {
    /// The `ssh` lines still to be run.
    lines: VecDeque<String>,
    /// The zmx session to attach to at the end, by its full name.
    zmx_session: String,
    /// The last line run, and the SSH session it ran in.
    last: Option<(String, SessionId)>,
    /// The block of the last line has ended, as it does both when its `ssh` ends and when the
    /// shell it logged in to takes the terminal over.
    last_ended: bool,
}

impl WayToFurtherHost {
    pub fn new(lines: Vec<String>, zmx_session: String) -> Self {
        Self {
            lines: lines.into(),
            zmx_session,
            last: None,
            last_ended: false,
        }
    }

    /// The command line `command` ended in the tab.
    pub fn command_ended(&mut self, command: &str) {
        if self
            .last
            .as_ref()
            .is_some_and(|(line, _)| line == command.trim())
        {
            self.last_ended = true;
        }
    }

    /// What is to be done now that `shell` waits at its prompt.
    pub fn next_step(&mut self, shell: &ShellAtPrompt) -> Step {
        if shell.is_of_login && self.last == shell.reached_by {
            return match self.lines.pop_front() {
                Some(line) => {
                    self.last = Some((line.clone(), shell.login));
                    self.last_ended = false;
                    Step::Run(line)
                }
                None => Step::Attach(zmx_reattach_line(&self.zmx_session)),
            };
        }
        let is_back = self
            .last
            .as_ref()
            .is_some_and(|(_, ran_in)| *ran_in == shell.login);
        if is_back && self.last_ended {
            Step::GiveUp
        } else {
            Step::Wait
        }
    }
}

#[cfg(test)]
#[path = "further_host_tests.rs"]
mod tests;
