// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! When the Warpify script may be typed into the shell of a zmx session: once the shell's line
//! editor reads, as [`super::prompt_watch`] says of any shell.
//!
//! Three signs, the surest that can be had first:
//! - bracketed paste turned on: zsh, fish and bash from 5.1 do so whenever they start reading,
//!   and zmx passes it on to a terminal that attaches later;
//! - the mode of the terminal in the session, read beside this one on the host, for a shell
//!   that says nothing (macOS's bash 3.2, or bracketed paste turned off);
//! - a prompt that stands still on the screen, where nothing can run beside the terminal.

use std::time::Duration;

use warp_terminal::shell::ShellType;

use super::foreground_shell::{ForegroundProgram, ProcessTable};
use super::prompt_watch::{CursorLine, LIMIT, ShellPromptWatch};

/// The shortest and the longest time between two looks at the terminal in the session. In
/// between it grows with the time waited.
const LOOK_AGAIN: (Duration, Duration) = (Duration::from_millis(500), Duration::from_secs(5));

/// What to do now about the shell of a zmx session that is to be warpified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The shell is at its prompt: type the script.
    Type,
    /// Look at the terminal in the session, and say with [`ZmxPromptWatch::looked`] what it
    /// showed.
    Look,
    /// Ask again a moment later.
    Wait,
    /// No prompt came in all this time.
    GiveUp,
}

/// When the next [`Step`] is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// At the start of the wait, or a moment after [`Step::Wait`].
    Anew,
    /// After [`Step::Look`], with what it showed, as [`ZmxPromptWatch::looked`] takes it.
    AfterLook(Option<bool>),
}

/// The wait for the prompt of one shell in one zmx session.
#[derive(Debug)]
pub struct ZmxPromptWatch {
    session: String,
    shell_type: ShellType,
    /// When to look at the terminal in the session next; `None` where that cannot be done.
    next_look: Option<Duration>,
    /// What the screen tells, where nothing else can be seen.
    screen: ShellPromptWatch,
}

impl ZmxPromptWatch {
    pub fn new(session: String, shell_type: ShellType) -> Self {
        Self {
            session,
            shell_type,
            next_look: Some(Duration::ZERO),
            screen: ShellPromptWatch::of_starting_shell(Some(shell_type)),
        }
    }

    /// Whether this waits for the prompt of this shell.
    pub fn is_for(&self, session: &str, shell_type: ShellType) -> bool {
        self.session == session && self.shell_type == shell_type
    }

    /// What to do `waited` after the shell was found, when `says_it_waits` tells whether
    /// bracketed paste is on. `line` reads the cursor's line, asked for only when it counts.
    pub fn next_step(
        &mut self,
        waited: Duration,
        says_it_waits: bool,
        line: impl FnOnce() -> CursorLine,
    ) -> Step {
        if says_it_waits {
            return Step::Type;
        }
        if waited >= LIMIT {
            return Step::GiveUp;
        }
        if let Some(next_look) = self.next_look {
            return if waited >= next_look {
                Step::Look
            } else {
                Step::Wait
            };
        }
        if self.screen.prompt_stands_still(waited, line()) {
            Step::Type
        } else {
            Step::Wait
        }
    }

    /// Takes what a look at the terminal in the session showed `waited` after the shell was
    /// found: whether a line editor reads there, or `None` when it could not be seen.
    pub fn looked(&mut self, waited: Duration, line_editor_reads: Option<bool>) -> Step {
        match line_editor_reads {
            Some(true) => Step::Type,
            Some(false) => {
                let (shortest, longest) = LOOK_AGAIN;
                self.next_look = Some(waited + (waited / 2).clamp(shortest, longest));
                Step::Wait
            }
            None => {
                self.next_look = None;
                Step::Wait
            }
        }
    }
}

/// Whether the line editor of the shell `shell_pid` reads, from what
/// [`crate::terminal::zmx::look_at_terminal_command`] printed: the terminal hands over every
/// key, shows none and has no key that quotes the next one, which bash and zsh turn off for
/// their line editors alone and not for a `read` of one key. `None` when the output does not
/// tell.
pub fn line_editor_reads(output: &str, shell_pid: i32) -> Option<bool> {
    let table = ProcessTable::parse(output);
    let program = table.foreground_program(table.foreground_group_of(shell_pid)?)?;
    let is_shell = program
        == ForegroundProgram::Shell {
            on_given_terminal: true,
        };
    let settings: Vec<&str> = output.split([';', '\n']).map(str::trim).collect();
    let quotes_next = settings
        .iter()
        .find_map(|setting| setting.strip_prefix("lnext = "))?;
    let is_off = |flag: &str| {
        settings
            .iter()
            .flat_map(|setting| setting.split_whitespace())
            .any(|word| word.strip_prefix('-') == Some(flag))
    };
    Some(is_shell && quotes_next == "<undef>" && is_off("icanon") && is_off("echo"))
}

#[cfg(test)]
#[path = "zmx_prompt_tests.rs"]
mod tests;
