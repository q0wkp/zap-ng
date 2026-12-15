// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Notices a model caught in a loop, writing the same paragraph or few paragraphs over and over
//! until it reaches its output limit (seen most with local and quantized models).
//!
//! Only the reply's text is watched, line by line: a run of identical lines, or of a group of up
//! to [`MAX_PERIOD`] lines repeated in the same order, counts once it repeats
//! [`MIN_REPEATS`] times and holds at least [`MIN_REPEATED_BYTES`]. Code (fenced or indented),
//! very long lines and short lines (table rules, labels, a lone bracket) repeat legitimately, so
//! they are not counted and a run cannot span them.

use std::collections::VecDeque;

/// The longest group of lines that is recognized as repeating.
const MAX_PERIOD: usize = 4;
/// How many times in a row the group has to occur.
const MIN_REPEATS: usize = 12;
/// How much repeated text it takes, so that a few short lines repeated do not count.
const MIN_REPEATED_BYTES: usize = 2 * 1024;
/// How many recent lines are kept.
const HISTORY_LINES: usize = 256;
/// A line longer than this is not counted (and is not kept whole while it streams in).
const MAX_LINE_BYTES: usize = 16 * 1024;
/// A line with fewer letters and digits than this is not counted.
const MIN_ALPHANUMERIC: usize = 16;

/// Watches the text of one reply as it streams in.
#[derive(Debug, Default)]
pub struct RepetitionDetector {
    /// The counted lines since the last break, newest last.
    lines: VecDeque<String>,
    /// The line still streaming in.
    pending: String,
    /// Whether the line streaming in has passed [`MAX_LINE_BYTES`].
    pending_too_long: bool,
    /// Whether the text is inside a fenced code block.
    in_fence: bool,
}

impl RepetitionDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the next piece of the reply's text. Returns true once the reply is repeating
    /// itself without end.
    pub fn push_text(&mut self, text: &str) -> bool {
        let mut runaway = false;
        let mut rest = text;
        while let Some(newline) = rest.find('\n') {
            self.extend_pending(&rest[..newline]);
            runaway |= self.finish_line();
            rest = &rest[newline + 1..];
        }
        self.extend_pending(rest);
        runaway
    }

    /// Forgets everything seen: a tool call in between means the model moved on.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn extend_pending(&mut self, piece: &str) {
        if self.pending_too_long {
            return;
        }
        if self.pending.len() + piece.len() > MAX_LINE_BYTES {
            self.pending_too_long = true;
            self.pending.clear();
        } else {
            self.pending.push_str(piece);
        }
    }

    fn finish_line(&mut self) -> bool {
        let line = std::mem::take(&mut self.pending);
        let too_long = std::mem::take(&mut self.pending_too_long);
        let line = line.trim_end();

        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            self.in_fence = !self.in_fence;
            self.lines.clear();
            return false;
        }
        if line.is_empty() {
            return false;
        }
        let is_indented_code = line.starts_with("    ") || line.starts_with('\t');
        let alphanumeric = line.chars().filter(|c| c.is_alphanumeric()).count();
        if self.in_fence || too_long || is_indented_code || alphanumeric < MIN_ALPHANUMERIC {
            self.lines.clear();
            return false;
        }

        if self.lines.len() == HISTORY_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line.to_owned());
        self.repeats_at_end()
    }

    /// Whether the newest lines end in a group repeated often enough.
    fn repeats_at_end(&self) -> bool {
        let lines = &self.lines;
        let n = lines.len();
        (1..=MAX_PERIOD).any(|period| {
            // How many times in a row the last `period` lines occur, counting back.
            let mut repeats = 1;
            while n >= (repeats + 1) * period
                && (0..period).all(|i| {
                    lines[n - (repeats + 1) * period + i] == lines[n - repeats * period + i]
                })
            {
                repeats += 1;
            }
            let group_bytes: usize = (n - period.min(n)..n).map(|i| lines[i].len()).sum();
            repeats >= MIN_REPEATS && group_bytes * repeats >= MIN_REPEATED_BYTES
        })
    }
}

/// A reply stopped because it kept repeating itself. Final: it is never retried, since the same
/// request would likely loop again; the text received so far stays in the conversation.
#[derive(Debug)]
pub struct ByopRepeatingReplyError;

impl std::error::Error for ByopRepeatingReplyError {}

impl std::fmt::Display for ByopRepeatingReplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::t!("ai-provider-error-repeating-reply"))
    }
}

#[cfg(test)]
#[path = "repetition_tests.rs"]
mod tests;
