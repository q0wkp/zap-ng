// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! An `ssh` the user typed into a local shell, outside the profiles: where it leads, read
//! from its command line, so that its tab gets the session toolbar too. The toolbar's
//! commands reach the host over a connection of their own, made with the same arguments
//! plus a control socket (see [`master_args`]), since the typed one has none.

use super::document::Profile;
use super::settings::ProfileSettings;

/// A typed interactive `ssh`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedSsh {
    /// The command line as it was typed, trimmed: running it again connects again.
    pub line: String,
    /// The arguments after `ssh`, options and destination, as the shell splits them.
    pub args: Vec<String>,
    /// The destination as it was typed (`web-1`, `deploy@web-1`).
    pub destination: String,
    /// The host the destination names, without its user or port: possibly an alias of the
    /// user's ssh configuration.
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
}

/// The options of OpenSSH's ssh that take a value.
const OPTIONS_WITH_VALUE: &str = "BbcDEeFIiJLlmOopPQRSWw";
/// The options after which ssh does not give the user a remote shell: no command (`-N`),
/// no terminal (`-T`), a forward of stdio (`-W`), the background (`-f`), a subsystem
/// (`-s`), a control command (`-O`), or no connection at all (`-G`, `-Q`, `-V`).
const NOT_INTERACTIVE: &str = "NTWfsOGQV";

/// Reads `tokens`, the command line `line` split as the shell splits it, as an interactive
/// ssh to one destination; `None` when it is anything else: another program, no
/// destination, a remote command, or an option that leaves no remote shell.
pub fn parse_typed_ssh(line: &str, tokens: &[String]) -> Option<TypedSsh> {
    let tokens = match tokens.first().map(String::as_str) {
        Some("command") => &tokens[1..],
        _ => tokens,
    };
    if tokens.first().map(String::as_str) != Some("ssh") {
        return None;
    }
    let args = tokens[1..].to_vec();
    let mut destination: Option<String> = None;
    let mut user = None;
    let mut port = None;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        index += 1;
        if arg == "--" {
            // Only the destination may follow: anything after it is a remote command.
            if destination.is_some() || index + 1 != args.len() {
                return None;
            }
            destination = Some(args[index].clone());
            break;
        }
        let Some(flags) = arg.strip_prefix('-').filter(|flags| !flags.is_empty()) else {
            if destination.is_some() {
                return None;
            }
            destination = Some(arg.clone());
            continue;
        };
        for (at, flag) in flags.char_indices() {
            if NOT_INTERACTIVE.contains(flag) {
                return None;
            }
            if !OPTIONS_WITH_VALUE.contains(flag) {
                continue;
            }
            // The value is the rest of the word, or the next word.
            let rest = &flags[at + flag.len_utf8()..];
            let value = if rest.is_empty() {
                let value = args.get(index)?.clone();
                index += 1;
                value
            } else {
                rest.to_string()
            };
            match flag {
                'l' => user = Some(value),
                'p' => port = Some(value.parse::<u16>().ok()?),
                _ => {}
            }
            break;
        }
    }
    let destination = destination?;
    let (destination_user, host, destination_port) = split_destination(&destination)?;
    Some(TypedSsh {
        line: line.trim().to_string(),
        args,
        host,
        // The destination's user and port win over -l and -p, as in ssh.
        user: destination_user.or(user),
        port: destination_port.or(port),
        destination,
    })
}

/// Splits `[user@]host` or `ssh://[user@]host[:port]` into its user, host and port.
fn split_destination(destination: &str) -> Option<(Option<String>, String, Option<u16>)> {
    let (rest, is_uri) = match destination.strip_prefix("ssh://") {
        Some(rest) => (rest, true),
        None => (destination, false),
    };
    let (user, mut host) = match rest.rfind('@') {
        Some(at) => (Some(rest[..at].to_string()), &rest[at + 1..]),
        None => (None, rest),
    };
    let mut port = None;
    if is_uri {
        host = host.trim_end_matches('/');
        if let Some(open) = host.strip_prefix('[') {
            let close = open.find(']')?;
            if let Some(text) = open[close + 1..].strip_prefix(':') {
                port = Some(text.parse::<u16>().ok()?);
            }
            host = &open[..close];
        } else if let Some((name, text)) = host.split_once(':') {
            port = Some(text.parse::<u16>().ok()?);
            host = name;
        }
    }
    if host.is_empty() || user.as_deref() == Some("") {
        return None;
    }
    Some((user, host.to_string(), port))
}

impl TypedSsh {
    /// A profile without an id that connects where the command does, as quick connect makes
    /// one. It names the destination as ssh's own configuration knows it, so that what the
    /// configuration says about the host still applies.
    pub fn profile(&self) -> Profile {
        Profile {
            name: self.destination.clone(),
            settings: ProfileSettings {
                host: Some(self.host.clone()),
                user: self.user.clone(),
                port: self.port,
                ..Default::default()
            },
            openssh_alias: Some(self.ssh_destination()),
            ..Default::default()
        }
    }

    /// The destination with the user and port the command gives, as one argument of ssh.
    pub fn ssh_destination(&self) -> String {
        let user = self
            .user
            .as_ref()
            .map(|user| format!("{user}@"))
            .unwrap_or_default();
        match self.port {
            Some(port) if self.host.contains(':') => format!("ssh://{user}[{}]:{port}", self.host),
            Some(port) => format!("ssh://{user}{}:{port}", self.host),
            None => format!("{user}{}", self.host),
        }
    }
}

/// Where `ssh -G` says a command connects to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedDestination {
    pub host: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
}

/// Reads the host name, user and port out of what `ssh -G` printed.
pub fn resolve_destination(ssh_g_output: &str) -> ResolvedDestination {
    let mut resolved = ResolvedDestination::default();
    for line in ssh_g_output.lines() {
        let Some((key, value)) = line.trim().split_once(' ') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key {
            "hostname" => resolved.host = Some(value.to_string()),
            "user" => resolved.user = Some(value.to_string()),
            "port" => resolved.port = value.parse().ok(),
            _ => {}
        }
    }
    resolved
}

/// The arguments of an ssh that makes, with the typed command's `args`, a connection of its
/// own listening at `control_path`, and goes into the background once it has logged in: it
/// stays until it is told to exit.
pub fn master_args(control_path: &str, args: &[String]) -> Vec<String> {
    let mut master = [
        "-f",
        "-N",
        "-o",
        "ControlMaster=yes",
        "-o",
        "ControlPersist=yes",
        "-o",
    ]
    .map(str::to_string)
    .to_vec();
    master.push(format!("ControlPath={control_path}"));
    master.extend(args.iter().cloned());
    master
}

#[cfg(test)]
#[path = "typed_tests.rs"]
mod tests;
