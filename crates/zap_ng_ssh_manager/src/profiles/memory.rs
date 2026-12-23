// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A host's memory: a text file in the host's directory that the user writes, and that
//! ZapNG's agent is given in a session on that host and may append to when the user asks.
//! This module says whose memory a session has, reads the file for the agent within a
//! limit, and appends a note to it.

use std::path::Path;

use super::command::{LoginUser, login_user};
use super::document::{Profile, ProfilesDocument};
use super::store::write_text;
use super::typed::TypedSsh;

/// The most of a memory file the agent is given, in bytes.
pub const MEMORY_CONTEXT_LIMIT: usize = 8192;
/// The longest note one call of the agent's tool may append, in bytes.
pub const MEMORY_NOTE_LIMIT: usize = 1024;

/// Whose memory it is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemoryOwner {
    /// The stored profile of this id.
    Profile(String),
    /// The host of `~/.ssh/config` with this alias, which has no stored profile.
    OpenSsh(String),
}

/// What an owner that is no stored profile is called where memories are listed by one
/// name: `openssh:<alias>`.
const OPENSSH_KEY_PREFIX: &str = "openssh:";

impl MemoryOwner {
    /// The owner as one name: the profile's id, or `openssh:<alias>`.
    pub fn key(&self) -> String {
        match self {
            MemoryOwner::Profile(id) => id.clone(),
            MemoryOwner::OpenSsh(alias) => format!("{OPENSSH_KEY_PREFIX}{alias}"),
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key.strip_prefix(OPENSSH_KEY_PREFIX) {
            Some(alias) => MemoryOwner::OpenSsh(alias.to_string()),
            None => MemoryOwner::Profile(key.to_string()),
        }
    }
}

/// Whose memory a session launched from `profile` has: a stored profile's own, a
/// `~/.ssh/config` host's by its alias. A quick connect, which is stored nowhere, has none.
pub fn launched_memory_owner(profile: &Profile) -> Option<MemoryOwner> {
    if profile.is_template {
        return None;
    }
    if profile.is_builtin {
        return profile.openssh_alias.clone().map(MemoryOwner::OpenSsh);
    }
    (!profile.id.is_empty()).then(|| MemoryOwner::Profile(profile.id.clone()))
}

/// Whose memory `typed`, an ssh the user ran by hand, has: that of the one stored profile
/// with the same host (either case) and port, and the same user when the command names
/// one; failing any, that of the `~/.ssh/config` host whose alias the command names.
/// `None` when several profiles fit, so that one host's memory never goes to another.
/// `env` gives the environment variables a profile's user may name.
pub fn typed_memory_owner(
    document: &ProfilesDocument,
    builtins: &[Profile],
    typed: &TypedSsh,
    env: impl Fn(&str) -> Option<String>,
) -> Option<MemoryOwner> {
    let port = typed.port.unwrap_or(22);
    let mut found = document.profiles.iter().filter(|profile| {
        let settings = document.resolve(profile).settings;
        if !settings.host.eq_ignore_ascii_case(&typed.host) || settings.port != port {
            return false;
        }
        let Some(user) = typed.user.as_deref() else {
            return true;
        };
        let credential = document
            .credential(&settings.credential)
            .filter(|credential| !credential.username.is_empty());
        match credential {
            Some(credential) => credential.username == user,
            None => match login_user(&settings.user, &env) {
                LoginUser::Named(name) => name == user,
                // A profile that asks for the user on every connection fits any.
                LoginUser::Ask => true,
            },
        }
    });
    if let Some(profile) = found.next() {
        return found
            .next()
            .is_none()
            .then(|| MemoryOwner::Profile(profile.id.clone()));
    }
    builtins
        .iter()
        .filter_map(|profile| profile.openssh_alias.as_ref())
        .find(|alias| **alias == typed.host)
        .map(|alias| MemoryOwner::OpenSsh(alias.clone()))
}

/// The memory file at `path` as text; empty when there is none or it cannot be read.
pub fn read_memory(path: &Path) -> String {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!("ssh profiles: could not read a memory file: {error}");
            }
            String::new()
        }
    }
}

/// What of the memory `text` the agent is given: all of it within
/// [`MEMORY_CONTEXT_LIMIT`]; of a longer one its beginning, up to the last whole line that
/// fits, and a closing line that says how much was left out. The beginning is kept since
/// the user orders the file, and notes are only ever appended.
pub fn context_excerpt(text: &str) -> String {
    let text = text.trim_end();
    if text.len() <= MEMORY_CONTEXT_LIMIT {
        return text.to_string();
    }
    let mut end = MEMORY_CONTEXT_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    // A first line longer than the limit is cut inside the line.
    let end = text[..end].rfind('\n').unwrap_or(end);
    let kept = text[..end].trim_end();
    format!(
        "{kept}\n[Memory cut here: {} of {} bytes shown. The rest is in the file only.]",
        kept.len(),
        text.len()
    )
}

/// Why a note was not appended.
#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    #[error("the note is empty")]
    Empty,
    #[error("the note is longer than {MEMORY_NOTE_LIMIT} bytes")]
    TooLong,
    #[error("the note holds a private key")]
    PrivateKey,
    #[error("the memory would be longer than {MEMORY_CONTEXT_LIMIT} bytes")]
    Full,
    #[error("the host's directory is not there")]
    NoDirectory,
    #[error("{0}")]
    Write(String),
}

/// Whether `text` holds the opening line of a PEM private key.
pub fn holds_private_key(text: &str) -> bool {
    text.contains("-----BEGIN") && text.contains("PRIVATE KEY-----")
}

/// The note as the one line it is stored as.
fn note_line(note: &str) -> String {
    let words: Vec<&str> = note.split_whitespace().collect();
    words.join(" ")
}

/// Appends `note` to the memory file at `path` as a list line, written whole through a
/// temporary file. The file is made when missing; its directory only when
/// `create_directory` says so (a `~/.ssh/config` host gets its directory with its first
/// note, a profile's is there or the profile is gone).
pub fn append_note(path: &Path, note: &str, create_directory: bool) -> Result<(), MemoryError> {
    let note = note_line(note);
    if note.is_empty() {
        return Err(MemoryError::Empty);
    }
    if note.len() > MEMORY_NOTE_LIMIT {
        return Err(MemoryError::TooLong);
    }
    if holds_private_key(&note) {
        return Err(MemoryError::PrivateKey);
    }
    if !create_directory && !path.parent().is_some_and(Path::is_dir) {
        return Err(MemoryError::NoDirectory);
    }
    let mut text = read_memory(path);
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("- ");
    text.push_str(&note);
    text.push('\n');
    if text.trim_end().len() > MEMORY_CONTEXT_LIMIT {
        return Err(MemoryError::Full);
    }
    write_text(path, &text).map_err(|error| MemoryError::Write(error.to_string()))
}

/// Makes the memory file at `path`, empty, when there is none, so that an editor can open
/// it.
pub fn ensure_memory_file(path: &Path) -> std::io::Result<()> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map(|_| ())
}

#[cfg(test)]
#[path = "memory_tests.rs"]
mod tests;
