// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Port forwards that belong to the program rather than to a terminal: each one an ssh of
//! its own that only forwards (`ssh -N`), started from a command the user typed, from the
//! port forwarding panel, or from a terminal's forward the user wanted kept. They outlive the
//! terminal they came from, reconnect when the connection drops, and are kept in a file so
//! that the panel still lists them, stopped, after the program restarts.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::document::{Profile, ProfilesDocument};
use super::prompts::is_connection_remark;
use super::settings::{ForwardType, ForwardedPort, ProfileSettings};
use super::store::{StoreError, load_file, save_file};
use super::typed::{OPTIONS_WITH_VALUE, TypedKind, TypedSsh, parse_typed_ssh};

/// The name of the file the program's port forwards are kept in, in the configuration
/// directory.
pub const APP_FORWARDS_FILE_NAME: &str = "port-forwards.toml";

/// How an app-level forward reaches its host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "via", rename_all = "kebab-case")]
pub enum ForwardHost {
    /// A stored SSH profile, by its id: what the profile says when the forward starts.
    Profile { id: String },
    /// The options and destination of an ssh the user typed, as ssh's own configuration
    /// reads them.
    Command {
        /// The options that say how to connect, each with its value.
        #[serde(default)]
        options: Vec<String>,
        destination: String,
    },
}

/// One port forward of the program's: a connection to one host carrying `ports`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppForward {
    pub id: String,
    pub host: ForwardHost,
    pub ports: Vec<ForwardedPort>,
}

/// The program's port forwards, as kept in [`APP_FORWARDS_FILE_NAME`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppForwardsFile {
    #[serde(default, rename = "forward")]
    pub forwards: Vec<AppForward>,
}

pub fn load_app_forwards(path: &Path) -> Result<AppForwardsFile, StoreError> {
    load_file(path)
}

pub fn save_app_forwards(path: &Path, file: &AppForwardsFile) -> Result<(), StoreError> {
    save_file(path, file)
}

/// An ssh the user typed that does nothing but forward ports: `-N`, possibly `-f`, and at
/// least one `-L`, `-R` or `-D`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForwardingSsh {
    pub ssh: TypedSsh,
    pub ports: Vec<ForwardedPort>,
}

impl ForwardingSsh {
    /// The forward that does what the command does, as one of the program's.
    pub fn app_forward(&self, id: String) -> AppForward {
        AppForward {
            id,
            host: ForwardHost::Command {
                options: self.ssh.connection_options(),
                destination: self.ssh.destination.clone(),
            },
            ports: self.ports.clone(),
        }
    }
}

/// Reads `tokens`, the command line `line` split as the shell splits it, as an ssh that only
/// forwards ports; `None` for anything else, also for a forward this program cannot keep for
/// itself (a Unix socket, a remote SOCKS proxy).
pub fn parse_forwarding_ssh(line: &str, tokens: &[String]) -> Option<ForwardingSsh> {
    // The program runs the ssh in the background itself: `-f` has nothing left to do.
    let tokens = without_background(tokens);
    let ssh = parse_typed_ssh(line, &tokens)?;
    if ssh.kind != TypedKind::ForwardsOnly {
        return None;
    }
    let ports = forwarded_ports(&ssh.options)?;
    if ports.is_empty() {
        return None;
    }
    Some(ForwardingSsh { ssh, ports })
}

/// `tokens` without ssh's `-f`, also where it stands among other flags (`-fN`). What follows
/// an option that takes a value is that value, not a flag.
fn without_background(tokens: &[String]) -> Vec<String> {
    let mut kept = Vec::with_capacity(tokens.len());
    let mut takes_value = false;
    let mut options_end = false;
    for (index, token) in tokens.iter().enumerate() {
        if index == 0 || takes_value || options_end || token == "--" {
            options_end |= token == "--";
            takes_value = false;
            kept.push(token.clone());
            continue;
        }
        let Some(flags) = token.strip_prefix('-').filter(|flags| !flags.is_empty()) else {
            kept.push(token.clone());
            continue;
        };
        let mut word = String::from("-");
        for (at, flag) in flags.char_indices() {
            if OPTIONS_WITH_VALUE.contains(flag) {
                word.push_str(&flags[at..]);
                takes_value = at + flag.len_utf8() == flags.len();
                break;
            }
            if flag != 'f' {
                word.push(flag);
            }
        }
        if word != "-" {
            kept.push(word);
        }
    }
    kept
}

/// The forwards among `options`, each option with its value; `None` when one of them is of a
/// form the program does not keep.
fn forwarded_ports(options: &[String]) -> Option<Vec<ForwardedPort>> {
    let mut ports = Vec::new();
    let mut words = options.iter();
    while let Some(word) = words.next() {
        let flags = word.trim_start_matches('-');
        for (at, flag) in flags.char_indices() {
            if !OPTIONS_WITH_VALUE.contains(flag) {
                continue;
            }
            let rest = &flags[at + flag.len_utf8()..];
            let value = if rest.is_empty() {
                words.next().cloned().unwrap_or_default()
            } else {
                rest.to_string()
            };
            let kind = match flag {
                'L' => Some(ForwardType::Local),
                'R' => Some(ForwardType::Remote),
                'D' => Some(ForwardType::Dynamic),
                _ => None,
            };
            if let Some(kind) = kind {
                ports.push(parse_forward_spec(kind, &value)?);
            }
            break;
        }
    }
    Some(ports)
}

/// The parts of a forward's specification, split at its colons; an address in brackets is
/// one part, without them.
fn spec_parts(spec: &str) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    let mut part = String::new();
    let mut chars = spec.chars();
    while let Some(c) = chars.next() {
        match c {
            '[' if part.is_empty() => {
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                    part.push(c);
                }
            }
            ':' => parts.push(std::mem::take(&mut part)),
            _ => part.push(c),
        }
    }
    parts.push(part);
    if parts.iter().any(|part| part.contains('/')) {
        // A Unix socket.
        return None;
    }
    Some(parts)
}

/// The address a forward listens at when its specification names none: ssh's own default,
/// the loopback addresses.
const DEFAULT_LISTEN: &str = "localhost";

/// Reads the value of an `-L`, `-R` or `-D` option.
pub fn parse_forward_spec(kind: ForwardType, spec: &str) -> Option<ForwardedPort> {
    let parts = spec_parts(spec)?;
    let port = |text: &str| text.parse::<u16>().ok().filter(|port| *port > 0);
    let listen_host = |text: &str| {
        if text.is_empty() {
            // An empty address listens on every interface; `*` says the same.
            "*".to_string()
        } else {
            text.to_string()
        }
    };
    let (host, listen_port, target) = match (kind, parts.as_slice()) {
        (ForwardType::Dynamic, [listen]) => (DEFAULT_LISTEN.to_string(), port(listen)?, None),
        (ForwardType::Dynamic, [host, listen]) => (listen_host(host), port(listen)?, None),
        (ForwardType::Local | ForwardType::Remote, [listen, address, target]) => (
            DEFAULT_LISTEN.to_string(),
            port(listen)?,
            Some((address.clone(), port(target)?)),
        ),
        (ForwardType::Local | ForwardType::Remote, [host, listen, address, target]) => (
            listen_host(host),
            port(listen)?,
            Some((address.clone(), port(target)?)),
        ),
        _ => return None,
    };
    let (target_address, target_port) = target.unwrap_or_default();
    Some(ForwardedPort {
        kind,
        host,
        port: listen_port,
        target_address,
        target_port,
        description: String::new(),
    })
}

impl AppForward {
    /// The profile that connects as the forward does: the stored one it names, or one
    /// without an id that connects where the typed command did, with its options. `None`
    /// when the stored profile is gone.
    pub fn profile(&self, document: &ProfilesDocument, builtins: &[Profile]) -> Option<Profile> {
        match &self.host {
            ForwardHost::Profile { id } => document
                .profile(id)
                .or_else(|| builtins.iter().find(|profile| &profile.id == id))
                .cloned(),
            ForwardHost::Command {
                options,
                destination,
            } => Some(Profile {
                name: destination.clone(),
                settings: ProfileSettings {
                    host: Some(destination.clone()),
                    ..Default::default()
                },
                openssh_alias: Some(destination.clone()),
                ssh_options: options.clone(),
                ..Default::default()
            }),
        }
    }

    /// A short name for the forward: its ports and where they lead.
    pub fn title(&self, host_name: &str) -> String {
        let ports: Vec<String> = self.ports.iter().map(short_port).collect();
        format!("{} \u{2192} {host_name}", ports.join(", "))
    }
}

/// One forward in a few characters: `-L 8080:localhost:80`.
pub fn short_port(port: &ForwardedPort) -> String {
    let listen = if port.host == DEFAULT_LISTEN {
        port.port.to_string()
    } else {
        format!("{}:{}", port.host, port.port)
    };
    match port.kind {
        ForwardType::Local => format!("-L {listen}:{}:{}", port.target_address, port.target_port),
        ForwardType::Remote => format!("-R {listen}:{}:{}", port.target_address, port.target_port),
        ForwardType::Dynamic => format!("-D {listen}"),
    }
}

/// What a line ssh printed says about the forward.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardLine {
    /// The connection is up and every forward is set up.
    Established,
    /// A forward could not be set up: the port is taken, or the server refused it. ssh ends
    /// (`ExitOnForwardFailure`), and trying again will not help.
    ForwardFailed(String),
    /// Something that is no debug output: an error or a warning.
    Message(String),
    /// Debug output.
    Debug,
}

/// Reads one line of what `ssh -v` printed.
pub fn classify_forward_line(line: &str) -> ForwardLine {
    let line = line.trim_end();
    const FORWARD_FAILURES: [&str; 5] = [
        "Address already in use",
        "cannot listen to port",
        "Could not request local forwarding",
        "remote port forwarding failed",
        "Could not request remote forwarding",
    ];
    if FORWARD_FAILURES
        .iter()
        .any(|failure| line.contains(failure))
    {
        let message = line.strip_prefix("debug1: ").unwrap_or(line);
        return ForwardLine::ForwardFailed(message.to_string());
    }
    if line.contains("Entering interactive session") {
        return ForwardLine::Established;
    }
    if line.starts_with("debug") || line.starts_with("OpenSSH_") || line.is_empty() {
        return ForwardLine::Debug;
    }
    if is_connection_remark(line) {
        return ForwardLine::Debug;
    }
    ForwardLine::Message(line.to_string())
}

/// Where a forward stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardStatus {
    /// Not running: never started since the program did, or stopped by the user.
    Stopped,
    /// The first connection is being made.
    Connecting,
    /// Connected, every forward set up.
    Up,
    /// The connection dropped; the next attempt starts after `delay`.
    Reconnecting { attempt: u32, delay: Duration },
    /// It ended and will not be tried again until the user does.
    Failed { error: String },
}

impl ForwardStatus {
    /// Whether an ssh runs or is about to.
    pub fn is_active(&self) -> bool {
        !matches!(self, ForwardStatus::Stopped | ForwardStatus::Failed { .. })
    }
}

/// How long to wait before the `attempt`th try to connect again (counted from one): one
/// second, doubled each time, never more than a minute.
pub fn reconnect_delay(attempt: u32) -> Duration {
    let seconds = 1u64 << attempt.saturating_sub(1).min(6);
    Duration::from_secs(seconds.min(60))
}

/// What the program does once a forward's ssh has ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AfterExit {
    Stop,
    Fail(String),
    Reconnect(u32),
}

/// Decides what follows the end of a forward's ssh. `stop_requested`: the user stopped it.
/// `status`: where it stood. `forward_failure`: what ssh said when a forward could not be set
/// up, if it did. `last_message`: the last thing ssh said that was not debug output.
pub fn after_exit(
    status: &ForwardStatus,
    stop_requested: bool,
    forward_failure: Option<&str>,
    last_message: Option<&str>,
) -> AfterExit {
    if stop_requested {
        return AfterExit::Stop;
    }
    if let Some(failure) = forward_failure {
        return AfterExit::Fail(failure.to_string());
    }
    match status {
        // It was up, or came back once: the network or the host may return.
        ForwardStatus::Up => AfterExit::Reconnect(1),
        ForwardStatus::Reconnecting { attempt, .. } => AfterExit::Reconnect(attempt + 1),
        _ => AfterExit::Fail(
            last_message
                .unwrap_or("ssh ended before the connection was made")
                .to_string(),
        ),
    }
}

#[cfg(test)]
#[path = "app_forwards_tests.rs"]
mod tests;
