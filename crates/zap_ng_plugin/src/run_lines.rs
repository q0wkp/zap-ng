// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What a call of a plugin wrote, kept in memory for as long as somebody may ask what went wrong.

use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

/// How much is kept of one call, in bytes. The oldest lines go first.
const MOST: usize = 64 * 1024;

/// How much is kept of one line, in bytes.
const MOST_OF_A_LINE: usize = 4 * 1024;

/// The shortest part of a secret that a line is searched for, in bytes. The whole of a secret is
/// searched for however short it is.
const SHORTEST_PART: usize = 4;

/// What stands in place of a line that held a secret.
const LEFT_OUT: &str = "(this line held a secret and is left out)";

/// The newest lines of a call, without those that held a secret.
#[derive(Default)]
pub struct RunLines {
    lines: VecDeque<Line>,
    bytes: usize,
    /// How many older lines were dropped.
    dropped: usize,
    secrets: BTreeSet<String>,
}

struct Line {
    at: Duration,
    /// The level of a line of the log, or what else wrote it.
    from: String,
    text: String,
}

impl RunLines {
    pub(crate) fn push(&mut self, at: Duration, from: &str, text: &str) {
        let text = if self.holds_secret(text) {
            LEFT_OUT.to_owned()
        } else if text.len() > MOST_OF_A_LINE {
            format!("{}…", &text[..text.floor_char_boundary(MOST_OF_A_LINE)])
        } else {
            text.to_owned()
        };
        self.bytes += text.len();
        self.lines.push_back(Line {
            at,
            from: from.to_owned(),
            text,
        });
        while self.bytes > MOST
            && let Some(oldest) = self.lines.pop_front()
        {
            self.bytes -= oldest.text.len();
            self.dropped += 1;
        }
    }

    /// Leaves out every line that holds `secret` or a part of it, those kept before too.
    pub(crate) fn keep_out(&mut self, secret: &str) {
        let secret = secret.trim();
        if secret.is_empty() {
            return;
        }
        self.secrets.insert(secret.to_owned());
        match serde_json::from_str::<serde_json::Value>(secret) {
            // Several secrets in one, as ZapNG keeps the keys of the providers.
            Ok(value @ (serde_json::Value::Array(_) | serde_json::Value::Object(_))) => {
                self.keep_out_texts(&value);
            }
            _ => self.keep_out_parts(secret),
        }
        for index in 0..self.lines.len() {
            if self.holds_secret(&self.lines[index].text) {
                let old = std::mem::replace(&mut self.lines[index].text, LEFT_OUT.to_owned());
                self.bytes = self.bytes - old.len() + LEFT_OUT.len();
            }
        }
    }

    fn keep_out_texts(&mut self, value: &serde_json::Value) {
        match value {
            serde_json::Value::String(text) => self.keep_out_parts(text),
            serde_json::Value::Array(values) => {
                values.iter().for_each(|value| self.keep_out_texts(value));
            }
            serde_json::Value::Object(values) => {
                values.values().for_each(|value| self.keep_out_texts(value));
            }
            _ => {}
        }
    }

    /// A private key has many lines, and what a line quotes has some characters escaped, so each
    /// part between those is searched for by itself.
    fn keep_out_parts(&mut self, text: &str) {
        let parts = text.split(['\n', '\r', '\\', '"']).map(str::trim);
        self.secrets.extend(
            parts
                .filter(|part| part.len() >= SHORTEST_PART)
                .map(str::to_owned),
        );
    }

    pub(crate) fn holds_secret(&self, text: &str) -> bool {
        self.secrets.iter().any(|secret| text.contains(secret))
    }
}

impl std::fmt::Display for RunLines {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.dropped > 0 {
            writeln!(f, "({} older lines are left out)", self.dropped)?;
        }
        for line in &self.lines {
            writeln!(
                f,
                "{:>9.3} s  {:<6}  {}",
                line.at.as_secs_f32(),
                line.from,
                line.text
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "run_lines_tests.rs"]
mod tests;
