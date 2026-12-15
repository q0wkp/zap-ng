// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What ssh asks and says while connecting, read so that the interface can show a dialog of
//! its own for each question.

use std::sync::LazyLock;

use regex::Regex;

/// A question ssh put to its askpass program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshPrompt {
    /// Whether to trust a host seen for the first time.
    HostKey {
        host: String,
        key_type: String,
        fingerprint: String,
    },
    /// The password of `user` on `host`.
    Password { user: String, host: String },
    /// The passphrase of the private key at `key`.
    Passphrase { key: String },
    /// A yes-or-no question other than the host key's.
    Confirm { text: String },
    /// Anything else, as keyboard-interactive authentication asks: a one-time code, a
    /// password under another wording.
    Other { text: String },
}

static HOST_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?s)authenticity of host '([^']*)' can't be established\..*?(\S+) key fingerprint is (\S+?)\.?\s",
    )
    .expect("a valid pattern")
});
static PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\(?(?:(.*)@)?([^@\s]+?)\)?'s password:\s*$").expect("a valid pattern")
});
static PASSPHRASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^Enter passphrase for (?:key )?'?(.*?)'?:\s*$").expect("a valid pattern")
});

/// The host of a host-key question without the address ssh adds to it: `web (10.0.0.1)`.
fn host_name(text: &str) -> String {
    text.split(" (").next().unwrap_or(text).to_string()
}

/// Reads the prompt ssh gave its askpass program. `confirm` says that ssh wants yes or no
/// (`SSH_ASKPASS_PROMPT=confirm`).
pub fn parse_prompt(text: &str, confirm: bool) -> SshPrompt {
    let trimmed = text.trim();
    if let Some(found) = HOST_KEY.captures(text) {
        return SshPrompt::HostKey {
            host: host_name(&found[1]),
            key_type: found[2].to_string(),
            fingerprint: found[3].to_string(),
        };
    }
    if confirm {
        return SshPrompt::Confirm {
            text: trimmed.to_string(),
        };
    }
    if let Some(found) = PASSPHRASE.captures(trimmed) {
        return SshPrompt::Passphrase {
            key: found[1].to_string(),
        };
    }
    if let Some(found) = PASSWORD.captures(trimmed) {
        return SshPrompt::Password {
            user: found
                .get(1)
                .map(|user| user.as_str().to_string())
                .unwrap_or_default(),
            host: found[2].to_string(),
        };
    }
    SshPrompt::Other {
        text: trimmed.to_string(),
    }
}

/// Whether a prompt that is not ssh's own password question still asks for a password, so
/// that a saved one can answer it and the answer may be offered for saving.
pub fn asks_for_password(text: &str) -> bool {
    text.to_lowercase().contains("password")
}

/// Whether `output`, what an ssh run in a terminal printed last, ends with its question for
/// the password of `user` on one of `hosts`: `user@host's password:`, or keyboard-interactive's
/// `(user@host) Password:`. A key's passphrase, or a password asked for another user or host
/// (a jump host's), is no such question.
pub fn typed_password_question(output: &str, user: &str, hosts: &[&str]) -> bool {
    let Some(line) = output
        .split(['\n', '\r'])
        .map(str::trim)
        .rfind(|line| !line.is_empty())
    else {
        return false;
    };
    let lower = line.to_lowercase();
    if !line.ends_with(':') || !lower.contains("password") || lower.contains("passphrase") {
        return false;
    }
    hosts.iter().any(|host| {
        let named = format!("{user}@{host}").to_lowercase();
        lower.contains(&format!("{named}'s password")) || lower.contains(&format!("({named})"))
    })
}

/// ssh's refusal to connect to a host whose key is not the one it knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedHostKey {
    pub host: String,
    pub key_type: String,
    /// The fingerprint of the key the host sent now.
    pub fingerprint: String,
    /// The file that holds the key known so far, and its line there.
    pub known_hosts_file: String,
    pub line: usize,
}

static CHANGED_FINGERPRINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"fingerprint for the (\S+) key sent by the remote host is\s+(\S+?)\.?\s")
        .expect("a valid pattern")
});
static OFFENDING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Offending (?:\S+ )?key in (.+):(\d+)").expect("a valid pattern"));
static CHANGED_HOST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:Host key for|\S+ host key for) (\S+) has changed").expect("a valid pattern")
});

/// Finds that refusal in what ssh printed.
pub fn parse_changed_host_key(output: &str) -> Option<ChangedHostKey> {
    if !output.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        return None;
    }
    let fingerprint = CHANGED_FINGERPRINT.captures(output)?;
    let offending = OFFENDING.captures(output)?;
    let host = CHANGED_HOST.captures(output)?;
    Some(ChangedHostKey {
        host: host[1].to_string(),
        key_type: fingerprint[1].to_string(),
        fingerprint: fingerprint[2].to_string(),
        known_hosts_file: offending[1].trim().to_string(),
        line: offending[2].parse().ok()?,
    })
}

/// Whether ssh's output says the server took none of what was offered.
pub fn authentication_was_rejected(output: &str) -> bool {
    output.lines().any(|line| {
        let line = line.trim();
        line.contains("Permission denied (") || line.ends_with("Too many authentication failures")
    })
}

/// What to do about a password question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasswordAnswer {
    /// Answer with the saved password without asking.
    UseSaved(String),
    /// Ask the user, with the saved password filled in when there is one.
    Ask { prefill: Option<String> },
}

/// The password questions of one connection attempt: a saved password answers the first one,
/// and when the server asks again it was wrong, so the user is asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PasswordPrompts {
    saved_was_tried: bool,
}

impl PasswordPrompts {
    pub fn next(&mut self, saved: Option<String>) -> PasswordAnswer {
        match saved {
            Some(password) if !self.saved_was_tried => {
                self.saved_was_tried = true;
                PasswordAnswer::UseSaved(password)
            }
            prefill => PasswordAnswer::Ask { prefill },
        }
    }
}

#[cfg(test)]
#[path = "prompts_tests.rs"]
mod tests;
