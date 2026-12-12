// Modified by q0wkp in 2026: added PasswordPromptWatch, which keeps the latest output to look in.

use lazy_static::lazy_static;
use regex::bytes::Regex;

const PASSWORD_PROMPT_PATTERN: &str = r"(?im)(password|passphrase)[^\n]*:\s*$";

lazy_static! {
    static ref PASSWORD_PROMPT_REGEX: Regex =
        Regex::new(PASSWORD_PROMPT_PATTERN).expect("password prompt regex must compile");
}

pub fn bytes_look_like_password_prompt(bytes: &[u8]) -> bool {
    PASSWORD_PROMPT_REGEX.is_match(bytes)
}

/// Looks for a password prompt in terminal output, of which it keeps the latest part.
#[derive(Default)]
pub struct PasswordPromptWatch {
    latest: Vec<u8>,
    has_new_output: bool,
}

impl PasswordPromptWatch {
    /// How much of the output is kept at least, as far as there is that much.
    const WINDOW: usize = 8 * 1024;

    /// Takes in what has been read from the terminal. Cheap, as it runs for every read.
    pub fn push(&mut self, output: &[u8]) {
        let output = &output[output.len().saturating_sub(Self::WINDOW)..];
        if self.latest.len() + output.len() > 2 * Self::WINDOW {
            let surplus = self.latest.len() + output.len() - Self::WINDOW;
            self.latest.drain(..surplus);
        }
        self.latest.extend_from_slice(output);
        self.has_new_output = true;
    }

    /// Whether the output holds a prompt. Once it does, what came before is forgotten, so that
    /// one prompt is reported once.
    pub fn take_prompt(&mut self) -> bool {
        let found = std::mem::take(&mut self.has_new_output)
            && bytes_look_like_password_prompt(&self.latest);
        if found {
            self.latest.clear();
        }
        found
    }
}

#[cfg(test)]
#[path = "password_prompt_tests.rs"]
mod tests;
