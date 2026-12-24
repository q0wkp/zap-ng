// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A host's memory: a text file in the host's directory that the user writes, and that
//! ZapNG's agent is given in a session on that host and may append to when the user asks.
//! This module says whose memory a session has, reads the file for the agent within a
//! limit, and appends a note to it.

use std::net::IpAddr;
use std::path::Path;

use super::command::{LoginUser, login_user};
use super::document::{Profile, ProfilesDocument};
use super::openssh::imported_profile_id;
use super::settings::ConnectionMode;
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

    /// The id by which a profile names this host as its jump host.
    fn jump_host_id(&self) -> String {
        match self {
            MemoryOwner::Profile(id) => id.clone(),
            MemoryOwner::OpenSsh(alias) => imported_profile_id(alias),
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
    let user = typed.user.as_deref();
    let mut found = document
        .profiles
        .iter()
        .filter(|profile| leads_to(document, profile, &typed.host, port, user, &env));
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

/// Whether `profile` is a login to `host` (in either case) at `port`, as `user` when one is
/// named.
fn leads_to(
    document: &ProfilesDocument,
    profile: &Profile,
    host: &str,
    port: u16,
    user: Option<&str>,
    env: impl Fn(&str) -> Option<String>,
) -> bool {
    let settings = document.resolve(profile).settings;
    if !settings.host.eq_ignore_ascii_case(host) || settings.port != port {
        return false;
    }
    let Some(user) = user else {
        return true;
    };
    let credential = document
        .credential(&settings.credential)
        .filter(|credential| !credential.username.is_empty());
    match credential {
        Some(credential) => credential.username == user,
        None => match login_user(&settings.user, env) {
            LoginUser::Named(name) => name == user,
            // A profile that asks for the user on every connection fits any.
            LoginUser::Ask => true,
        },
    }
}

/// Where an ssh typed on another host leads, as that host's own configuration resolved it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NestedTarget {
    pub host: String,
    pub port: u16,
    /// The user, when one was named.
    pub user: Option<String>,
    /// Whether that host connects to it itself, by no jump host or proxy command.
    pub is_direct: bool,
}

/// Whose memory a session has that an ssh typed on another host started: that of the one
/// stored profile that leads to the same address, port and, when one was named, user. `None`
/// when no profile or several do, and where the address may be another machine's here than it
/// is there. An address of a private network, or a name without a domain, is one machine's
/// only to a profile that connects by way of `typed_on`, the host the ssh was typed on. An
/// alias of either host's `~/.ssh/config` is no evidence at all.
pub fn nested_memory_owner(
    document: &ProfilesDocument,
    builtins: &[Profile],
    target: &NestedTarget,
    typed_on: Option<&MemoryOwner>,
    env: impl Fn(&str) -> Option<String>,
) -> Option<MemoryOwner> {
    let scope = address_scope(&target.host);
    let jump_host = typed_on.map(MemoryOwner::jump_host_id);
    let mut found = document.profiles.iter().filter(|profile| {
        let is_same_machine = match scope {
            AddressScope::Everywhere => true,
            AddressScope::Network => {
                let settings = document.resolve(profile).settings;
                target.is_direct
                    && settings.connection_mode() == ConnectionMode::JumpHost
                    && jump_host.as_deref() == Some(settings.jump_host.as_str())
            }
            AddressScope::Machine => false,
        };
        is_same_machine
            && !is_renamed_by_openssh(builtins, &target.host)
            && leads_to(
                document,
                profile,
                &target.host,
                target.port,
                target.user.as_deref(),
                &env,
            )
    });
    let owner = MemoryOwner::Profile(found.next()?.id.clone());
    found.next().is_none().then_some(owner)
}

/// Whether `~/.ssh/config` leads the name `host` to another one, so that a profile with it is
/// not a login to the machine of that name.
fn is_renamed_by_openssh(builtins: &[Profile], host: &str) -> bool {
    builtins.iter().any(|profile| {
        profile
            .openssh_alias
            .as_ref()
            .is_some_and(|alias| alias.eq_ignore_ascii_case(host))
            && profile
                .settings
                .host
                .as_ref()
                .is_some_and(|address| !address.eq_ignore_ascii_case(host))
    })
}

/// How far an address means the same machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddressScope {
    Everywhere,
    /// Inside one network: a private address, a name without a domain or of a local one.
    Network,
    /// On one machine: the loopback.
    Machine,
}

/// The top-level names of domains that a network gives out itself.
const LOCAL_DOMAINS: &[&str] = &[
    "arpa",
    "corp",
    "home",
    "internal",
    "intranet",
    "invalid",
    "lan",
    "local",
    "localdomain",
    "private",
    "test",
];

fn address_scope(host: &str) -> AddressScope {
    let host = host.to_ascii_lowercase();
    if let Ok(address) = host.parse::<IpAddr>() {
        return ip_scope(address.to_canonical());
    }
    match host.trim_end_matches('.').rsplit_once('.') {
        None if host.trim_end_matches('.') == "localhost" => AddressScope::Machine,
        Some((_, "localhost")) => AddressScope::Machine,
        None => AddressScope::Network,
        // `127.1` is an address too, in a form only some programs read.
        Some((_, last)) if last.bytes().all(|byte| byte.is_ascii_digit()) => AddressScope::Machine,
        Some((_, last)) if LOCAL_DOMAINS.contains(&last) => AddressScope::Network,
        Some(_) => AddressScope::Everywhere,
    }
}

fn ip_scope(address: IpAddr) -> AddressScope {
    if address.is_loopback() || address.is_unspecified() {
        return AddressScope::Machine;
    }
    let is_of_a_network = match address {
        IpAddr::V4(address) => {
            let [first, second, ..] = address.octets();
            // 100.64.0.0/10 is what carriers and overlay networks hand out.
            address.is_private() || address.is_link_local() || (first == 100 && second & 0xc0 == 64)
        }
        IpAddr::V6(address) => address.is_unique_local() || address.is_unicast_link_local(),
    };
    if is_of_a_network {
        AddressScope::Network
    } else {
        AddressScope::Everywhere
    }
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
