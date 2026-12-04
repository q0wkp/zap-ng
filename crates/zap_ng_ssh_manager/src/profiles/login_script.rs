// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Login scripts: what a profile types by itself after login, each step when the output shows
//! what it expects.

use regex::Regex;

use super::settings::LoginScript;

/// Reads the escapes of a script's text: `\a \b \e \f \n \r \t \v`, `\xNN`, `\uNNNN`, and a
/// backslash before any other character for that character.
pub fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some(escaped) = chars.next() else {
            out.push('\\');
            break;
        };
        let digits = match escaped {
            'x' => 2,
            'u' => 4,
            _ => 0,
        };
        if digits > 0 {
            let hex: String = chars.clone().take(digits).collect();
            let code = (hex.len() == digits)
                .then(|| u32::from_str_radix(&hex, 16).ok())
                .flatten();
            if let Some(decoded) = code.and_then(char::from_u32) {
                out.push(decoded);
                chars.nth(digits - 1);
                continue;
            }
        }
        out.push(match escaped {
            'a' => '\x07',
            'b' => '\x08',
            'e' => '\x1b',
            'f' => '\x0c',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'v' => '\x0b',
            other => other,
        });
    }
    out
}

enum Expect {
    Text(String),
    Pattern(Regex),
}

struct Step {
    expect: Expect,
    send: String,
    optional: bool,
}

/// The steps of a profile's login scripts still waiting for their output.
pub struct LoginScripts {
    steps: Vec<Step>,
}

impl LoginScripts {
    /// Returns the scripts, and what the steps that expect nothing type at once: those at the
    /// head of the list, up to the first step that waits for output.
    pub fn start(scripts: &[LoginScript]) -> (Self, Vec<String>) {
        let waiting_from = scripts
            .iter()
            .position(|script| !script.expect.is_empty())
            .unwrap_or(scripts.len());
        let immediate = scripts[..waiting_from]
            .iter()
            .map(|script| format!("{}\n", unescape(&script.send)))
            .collect();
        let steps = scripts[waiting_from..]
            .iter()
            .filter_map(|script| {
                let expect = if script.is_regex {
                    // A pattern that is not valid can never match: the step is left out, as
                    // an optional one that did not match would be.
                    Expect::Pattern(Regex::new(&script.expect).ok()?)
                } else {
                    Expect::Text(unescape(&script.expect))
                };
                Some(Step {
                    expect,
                    send: format!("{}\n", unescape(&script.send)),
                    optional: script.optional,
                })
            })
            .collect();
        (Self { steps }, immediate)
    }

    pub fn is_done(&self) -> bool {
        self.steps.is_empty()
    }

    /// Takes a piece of the session's output and returns what to type for it. The steps are
    /// tried in order: one that matches types its text and is done; an optional one that
    /// does not match is dropped; a required one that does not match waits for more output,
    /// and so do the steps after it.
    pub fn feed(&mut self, output: &str) -> Vec<String> {
        let mut typed = Vec::new();
        while let Some(step) = self.steps.first() {
            let matched = match &step.expect {
                Expect::Text(text) => output.contains(text.as_str()),
                Expect::Pattern(pattern) => pattern.is_match(output),
            };
            if matched {
                typed.push(self.steps.remove(0).send);
            } else if step.optional {
                self.steps.remove(0);
            } else {
                break;
            }
        }
        typed
    }
}

#[cfg(test)]
#[path = "login_script_tests.rs"]
mod tests;
