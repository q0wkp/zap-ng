//! When a script may be typed into a shell: once its line editor reads.
//!
//! Until then the terminal collects whole lines for whatever runs, and keeps only the start of
//! a long one: 1024 bytes on macOS, 4096 on Linux. A shell that is still reading its startup
//! files, or drawing its next prompt, would get a part of the script and never its Enter.
//!
//! zsh, fish and bash from 5.1 tell when they start reading by turning bracketed paste on. A
//! shell that says nothing (macOS's bash 3.2) is taken to read once a prompt stands still.

use std::time::Duration;

use instant::Instant;
use warp_terminal::model::BlockId;
use warp_terminal::model::grid::RespectDisplayedOutput;
use warp_terminal::model::grid::grid_handler::GridHandler;
use warp_terminal::model::secrets::RespectObfuscatedSecrets;
use warp_terminal::shell::ShellType;

/// The time between two looks at the shell.
pub const LOOK_INTERVAL: Duration = Duration::from_millis(50);
/// The wait ends after 10 minutes without a prompt.
pub const LIMIT: Duration = Duration::from_secs(600);
/// How long the line editor has to go on reading in the same row. A program that started the
/// shell may have typed a command ahead, which runs at the first prompt: `poetry shell` sources
/// the project's virtualenv that way.
const SETTLED: Duration = Duration::from_millis(100);
/// How long a prompt stands still before it counts for a shell that says nothing.
const STILL: Duration = Duration::from_secs(1);
/// The same for a zsh or fish that is starting. They nearly always say that they read, and a
/// theme may draw a prompt long before that.
const STILL_THOUGH_SILENT: Duration = Duration::from_secs(10);

/// What to do now about a shell that is to be typed into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The shell is at its prompt: type.
    Type,
    /// Ask again a moment later.
    Wait,
    /// No prompt came in all this time, or the user types there.
    GiveUp,
}

/// The line the cursor stands in, whole where it is wrapped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CursorLine {
    pub row: usize,
    /// What it holds before the cursor.
    pub before_cursor: String,
}

impl CursorLine {
    pub fn of_grid(grid: &GridHandler) -> Self {
        let cursor = grid.cursor_point();
        Self {
            row: cursor.row,
            before_cursor: grid.bounds_to_string(
                grid.line_search_left(cursor),
                cursor,
                false,
                RespectObfuscatedSecrets::No,
                false,
                RespectDisplayedOutput::No,
            ),
        }
    }

    /// Whether this can be a prompt, and not a question (a password) or a word on what a
    /// startup file does.
    fn may_be_prompt(&self) -> bool {
        let text = self.before_cursor.trim_end();
        !text.is_empty() && !text.ends_with([':', '?', '.', '\u{2026}'])
    }
}

/// A subshell that is warpified once it is at its prompt.
#[derive(Debug)]
pub struct AwaitedSubshell {
    pub watch: ShellPromptWatch,
    pub since: Instant,
    /// The block of the command that started the subshell.
    pub block_id: BlockId,
    pub shell_type: Option<ShellType>,
    pub triggered_by_rc_file_snippet: bool,
}

/// The wait for the prompt of one shell.
#[derive(Debug)]
pub struct ShellPromptWatch {
    /// How long a prompt has to stand still when the shell says nothing.
    still: Duration,
    /// The row the line editor reads in, and since when.
    reads_in: Option<(usize, Duration)>,
    /// The line the cursor stands in, and since when it has been the same.
    line: Option<(CursorLine, Duration)>,
    /// Whether the user typed something and has not pressed Enter yet.
    has_unsent_input: bool,
    /// Whether the user typed at a prompt.
    is_in_use: bool,
}

impl ShellPromptWatch {
    fn new(still: Duration) -> Self {
        Self {
            still,
            reads_in: None,
            line: None,
            has_unsent_input: false,
            is_in_use: false,
        }
    }

    /// The wait for the first prompt of a shell that may still be starting.
    pub fn of_starting_shell(shell_type: Option<ShellType>) -> Self {
        Self::new(match shell_type {
            Some(ShellType::Zsh | ShellType::Fish) => STILL_THOUGH_SILENT,
            _ => STILL,
        })
    }

    /// The wait for the prompt that follows a command.
    pub fn of_next_prompt() -> Self {
        Self::new(STILL)
    }

    /// What to do `waited` after the wait began, when `says_it_reads` tells whether bracketed
    /// paste is on.
    pub fn next_step(&mut self, waited: Duration, says_it_reads: bool, line: CursorLine) -> Step {
        if self.is_in_use || waited >= LIMIT {
            return Step::GiveUp;
        }
        let reads = if says_it_reads {
            let since = match self.reads_in {
                Some((row, since)) if row == line.row => since,
                _ => waited,
            };
            self.reads_in = Some((line.row, since));
            waited - since >= SETTLED
        } else {
            self.reads_in = None;
            self.prompt_stands_still(waited, line)
        };
        match (reads, self.has_unsent_input) {
            (false, _) => Step::Wait,
            (true, false) => Step::Type,
            // Typing would take away what the user has begun to write.
            (true, true) => Step::GiveUp,
        }
    }

    /// Whether `line`, seen `waited` after the wait began, is a prompt that has stood still.
    pub fn prompt_stands_still(&mut self, waited: Duration, line: CursorLine) -> bool {
        let since = match &self.line {
            Some((seen, since)) if *seen == line => *since,
            _ => waited,
        };
        let is_still = line.may_be_prompt() && waited - since >= self.still;
        self.line = Some((line, since));
        is_still
    }

    /// Notes that the user typed `bytes` while the cursor stood in `line`. An answer to a
    /// question (the password of `sudo`) leaves the wait as it is, and what is typed at a prompt
    /// ends it: the shell is the user's from then on.
    pub fn user_typed(&mut self, bytes: &[u8], says_it_reads: bool, line: &CursorLine) {
        if says_it_reads || line.may_be_prompt() {
            self.is_in_use = true;
        }
        // Enter, ctrl-c and ctrl-d leave nothing behind.
        self.has_unsent_input = !matches!(bytes.last(), Some(b'\r' | b'\n' | 0x03 | 0x04));
    }
}

#[cfg(test)]
#[path = "prompt_watch_tests.rs"]
mod tests;
