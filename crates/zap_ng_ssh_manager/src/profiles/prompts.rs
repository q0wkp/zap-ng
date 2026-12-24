// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What ssh asks and says while connecting, read so that the interface can show a dialog of
//! its own for each question. The texts were compared with the source of OpenSSH 9.0 to
//! 10.6; what stands around the values (a colon, a full stop) may change between releases.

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
    /// The security key is to be touched. Nothing is answered: ssh goes on once it was.
    SecurityKeyTouch {
        key_type: String,
        fingerprint: String,
    },
    /// A yes-or-no question other than the host key's, or one about a host key that names no
    /// key to show.
    Confirm { text: String },
    /// Anything else, as keyboard-interactive authentication asks: a one-time code, a
    /// password under another wording.
    Other { text: String },
}

// `ED25519 key fingerprint is SHA256:....` up to OpenSSH 10.0, `ED25519 key fingerprint is:
// SHA256:...` since 10.1. `established` ends the sentence only when no key of another type
// is known for the host.
static HOST_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?s)authenticity of host '([^']*)' can't be established.*?(\S+) key fingerprint is\s*:?\s+(\S+?)\.?\s",
    )
    .expect("a valid pattern")
});
static PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\(?(?:(.*)@)?([^@\s]+?)\)?'s password:\s*$").expect("a valid pattern")
});
static PASSPHRASE: LazyLock<Regex> = LazyLock::new(|| {
    // ssh asks for `key '<path>'`, ssh-add for the bare path, and again after a wrong answer.
    Regex::new(
        r"^(?:Enter passphrase|Bad passphrase, try again) for (?:key )?'?(.*?)'?(?: \(will confirm each use\))?:\s*$",
    )
    .expect("a valid pattern")
});
static SECURITY_KEY_TOUCH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^Confirm user presence for key (\S+) (\S+)$").expect("a valid pattern")
});
/// How ssh ends a question about a host key, whatever it says before: it wants `yes` or `no`,
/// and does not say so in `SSH_ASKPASS_PROMPT`.
const HOST_KEY_CHOICE: &str = "continue connecting (yes/no";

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
    if confirm || text.contains(HOST_KEY_CHOICE) {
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

/// Reads what ssh gave its askpass program as a notice (`SSH_ASKPASS_PROMPT=none`): `Some` for
/// one that asks the user to do something.
pub fn parse_notice(text: &str) -> Option<SshPrompt> {
    let found = SECURITY_KEY_TOUCH.captures(text.trim())?;
    Some(SshPrompt::SecurityKeyTouch {
        key_type: found[1].to_string(),
        fingerprint: found[2].to_string(),
    })
}

/// Whether a prompt that is not ssh's own password question still asks for a password, so
/// that a saved one can answer it and the answer may be offered for saving.
pub fn asks_for_password(text: &str) -> bool {
    text.to_lowercase().contains("password")
}

/// Whose password `prompt` asks for: ssh names the user in its own password question, and
/// before what a host asks by keyboard-interactive, as `(user@host) Password:`.
pub fn asked_user(prompt: &SshPrompt) -> Option<&str> {
    let user = match prompt {
        SshPrompt::Password { user, .. } => user.as_str(),
        SshPrompt::Other { text } => {
            let (address, _) = text.strip_prefix('(')?.split_once(')')?;
            address.rsplit_once('@')?.0
        }
        _ => return None,
    };
    (!user.is_empty()).then_some(user)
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
    Regex::new(r"fingerprint for the (\S+) key sent by the remote host is\s*:?\s+(\S+?)\.?\s")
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

/// Whether `line` is a remark ssh makes while it connects, and goes on: it tells neither that
/// the login failed nor that it is done.
pub fn is_connection_remark(line: &str) -> bool {
    let line = line.trim();
    // The three lines about a key exchange that is not post-quantum, since OpenSSH 10.1.
    line.starts_with("** ")
        || line.contains("not using a post-quantum key exchange")
        || line.starts_with("Warning: Permanently added")
        // Two lines about an old server, since 10.3.
        || line.contains("this server does not support rekeying")
        || line.starts_with("This session will eventually fail")
}

/// Whether `output`, what an ssh run in a terminal printed last, ends with its request to
/// touch the security key.
pub fn waits_for_security_key(output: &str) -> bool {
    output
        .split(['\n', '\r'])
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .is_some_and(|line| line.to_lowercase().starts_with("confirm user presence"))
}

/// What an ssh that opens no remote terminal (`-N`, `-T`) says of its login by what it
/// printed last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginOutput {
    /// A question waits for the user, or the security key for a touch.
    Asking,
    /// The last question was answered, or ssh said something about the login: a rejection or
    /// the next question may follow.
    Answered,
    /// Neither, as after a login that asked nothing.
    Quiet,
}

/// Reads `output`, what an ssh without a remote terminal printed last. ssh leaves the cursor
/// behind a question; the line ends once the answer was typed, a hidden one too.
pub fn login_output(output: &str) -> LoginOutput {
    if waits_for_security_key(output) {
        return LoginOutput::Asking;
    }
    let (ended, unfinished) = output.rsplit_once('\n').unwrap_or(("", output));
    if is_login_question(unfinished) {
        return LoginOutput::Asking;
    }
    let Some(last) = ended.lines().map(str::trim).rfind(|line| !line.is_empty()) else {
        return LoginOutput::Quiet;
    };
    let lower = last.to_lowercase();
    if is_login_question(last)
        || is_connection_remark(last)
        || lower.starts_with("user presence confirmed")
        || lower.starts_with("permission denied")
    {
        LoginOutput::Answered
    } else {
        LoginOutput::Quiet
    }
}

/// Whether `line` is a question of ssh's, with or without the answer typed behind it.
fn is_login_question(line: &str) -> bool {
    // Whom keyboard-interactive's questions are for stands before them: `(user@host) Code: `.
    static INTERACTIVE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\([^()\s]+@[^()\s]+\) ").expect("a valid pattern"));
    let line = line.trim();
    line.ends_with(':')
        || line.contains(HOST_KEY_CHOICE)
        // Asked again after an answer that was neither.
        || line.starts_with("Please type 'yes', 'no'")
        || INTERACTIVE.is_match(line)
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
