// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! An `ssh` the user ran in a local shell, outside the profiles: where it leads, read from
//! its command line or from the arguments of the running ssh, so that its tab gets the
//! session toolbar too. The toolbar's commands reach the host over a connection of their
//! own, made with the same options plus a control socket (see [`master_args`]), since the
//! typed one has none.

use super::document::Profile;
use super::settings::{ProfileSettings, ResolvedSettings};

/// What the ssh gives the user once it has logged in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypedKind {
    /// The remote login shell, in a terminal.
    Shell,
    /// A remote command in a terminal (`-t`), such as an editor or `tmux attach`.
    Command,
    /// No command at all (`-N`): the connection carries port forwards alone.
    ForwardsOnly,
    /// The remote login shell without a terminal (`-T`).
    NoTerminal,
}

/// A typed ssh that stays with the user: a session, not a command that runs and ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedSsh {
    /// The command line that runs it again: as it was typed when it was one plain ssh,
    /// otherwise `ssh` with its arguments.
    pub line: String,
    /// The arguments after `ssh`: options, destination and remote command.
    pub args: Vec<String>,
    /// The options alone, each with its value, in their order.
    pub options: Vec<String>,
    /// The destination as it was typed (`web-1`, `deploy@web-1`).
    pub destination: String,
    /// The host the destination names, without its user or port: possibly an alias of the
    /// user's ssh configuration.
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    /// The remote command and its arguments, empty for none.
    pub remote_command: Vec<String>,
    pub kind: TypedKind,
}

/// The options of OpenSSH's ssh that take a value.
pub(super) const OPTIONS_WITH_VALUE: &str = "BbcDEeFIiJLlmOopPQRSWw";
/// The options after which the ssh is no session of the user's: a forward of stdio (`-W`),
/// the background (`-f`), a subsystem (`-s`), a control command (`-O`), or no connection
/// at all (`-G`, `-Q`, `-V`).
const NOT_A_SESSION: &str = "WfsOGQV";

/// Reads `tokens`, the command line `line` split as the shell splits it, as an ssh to one
/// destination that stays with the user; `None` when it is anything else: another program,
/// no destination, a remote command that runs without a terminal, or an option that makes
/// it no session.
pub fn parse_typed_ssh(line: &str, tokens: &[String]) -> Option<TypedSsh> {
    let tokens = match tokens.first().map(String::as_str) {
        Some("command") => &tokens[1..],
        _ => tokens,
    };
    if tokens.first().map(String::as_str) != Some("ssh") {
        return None;
    }
    let args = tokens[1..].to_vec();
    let mut options = Vec::new();
    let mut destination: Option<String> = None;
    let mut remote_command = Vec::new();
    let mut user = None;
    let mut port = None;
    let (mut terminal, mut no_terminal, mut no_command) = (false, false, false);
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        index += 1;
        if arg == "--" {
            // Only the destination, then the remote command, may follow.
            if destination.is_none() {
                destination = Some(args.get(index)?.clone());
                index += 1;
            }
            remote_command = args[index..].to_vec();
            break;
        }
        let Some(flags) = arg.strip_prefix('-').filter(|flags| !flags.is_empty()) else {
            if destination.is_some() {
                // ssh reads options after the destination; the first word that is none
                // starts the remote command.
                remote_command = args[index - 1..].to_vec();
                break;
            }
            destination = Some(arg.clone());
            continue;
        };
        options.push(arg.clone());
        for (at, flag) in flags.char_indices() {
            if NOT_A_SESSION.contains(flag) {
                return None;
            }
            match flag {
                't' => terminal = true,
                'T' => no_terminal = true,
                'N' => no_command = true,
                _ => {}
            }
            if !OPTIONS_WITH_VALUE.contains(flag) {
                continue;
            }
            // The value is the rest of the word, or the next word.
            let rest = &flags[at + flag.len_utf8()..];
            let value = if rest.is_empty() {
                let value = args.get(index)?.clone();
                index += 1;
                options.push(value.clone());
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
    let kind = match (remote_command.is_empty(), no_command, terminal, no_terminal) {
        (true, true, _, _) => TypedKind::ForwardsOnly,
        (true, false, _, true) => TypedKind::NoTerminal,
        (true, false, _, false) => TypedKind::Shell,
        // A remote command runs in a terminal only when one is asked for: without, it is a
        // command that prints and ends.
        (false, false, true, false) => TypedKind::Command,
        _ => return None,
    };
    let (destination_user, host, destination_port) = split_destination(&destination)?;
    Some(TypedSsh {
        line: line.trim().to_string(),
        args,
        options,
        host,
        // The destination's user and port win over -l and -p, as in ssh.
        user: destination_user.or(user),
        port: destination_port.or(port),
        destination,
        remote_command,
        kind,
    })
}

/// The keepalive and connect timeout the Warpify wrapper gives an ssh typed into a local
/// shell where the user's ssh configuration sets none: the SSH manager's defaults, which
/// every profile inherits too, in whole seconds as ssh takes them. An interval or a timeout
/// of 0 is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypedSshTimeouts {
    pub keepalive_interval: u32,
    pub keepalive_count_max: u32,
    pub connect_timeout: u32,
}

impl TypedSshTimeouts {
    pub fn of(defaults: &ResolvedSettings) -> Self {
        let seconds = |milliseconds| match milliseconds {
            0 => 0,
            milliseconds => super::command::seconds(milliseconds),
        };
        Self {
            keepalive_interval: seconds(defaults.keepalive_interval),
            keepalive_count_max: defaults.keepalive_count_max,
            connect_timeout: seconds(defaults.ready_timeout),
        }
    }

    /// The environment variables that carry them to the wrapper in a local shell.
    pub fn env(&self) -> [(&'static str, String); 3] {
        [
            (
                "ZAP_NG_SSH_KEEPALIVE_INTERVAL",
                self.keepalive_interval.to_string(),
            ),
            (
                "ZAP_NG_SSH_KEEPALIVE_COUNT",
                self.keepalive_count_max.to_string(),
            ),
            (
                "ZAP_NG_SSH_CONNECT_TIMEOUT",
                self.connect_timeout.to_string(),
            ),
        ]
    }
}

/// The arguments the Warpify wrapper of ZapNG's shell integration gave the ssh it ran for
/// the user: the user's own, and the control socket the wrapper made the ssh listen at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnwrappedArgs {
    pub args: Vec<String>,
    pub control_path: Option<String>,
}

/// Takes off what the Warpify wrapper adds to the arguments `args` of a running ssh: its
/// control socket, keepalive and connect timeout options and `-t` in front, the script that
/// sets the remote shell up at the end (`ssh -o ControlMaster=.. -o ControlPath=..
/// [-o ServerAlive..] [-o ConnectTimeout=..] -t
/// <the user's arguments> <script>`). Arguments of an ssh the wrapper did not run come back
/// as they are.
pub fn without_warpify_wrapper(args: &[String]) -> UnwrappedArgs {
    let unchanged = UnwrappedArgs {
        args: args.to_vec(),
        control_path: None,
    };
    let Some((script, rest)) = args.split_last() else {
        return unchanged;
    };
    if !script.contains("WARP_IS_SSH") {
        return unchanged;
    }
    let mut rest = rest;
    let mut control_path = None;
    let mut seen_master = false;
    while let [flag, value, tail @ ..] = rest {
        if flag != "-o" {
            break;
        }
        if let Some(mode) = value.strip_prefix("ControlMaster=") {
            seen_master = !mode.is_empty();
        } else if let Some(path) = value.strip_prefix("ControlPath=") {
            control_path = Some(path.to_string());
        } else if !value.starts_with("ServerAliveInterval=")
            && !value.starts_with("ServerAliveCountMax=")
            && !value.starts_with("ConnectTimeout=")
        {
            break;
        }
        rest = tail;
    }
    match rest {
        [terminal, user_args @ ..] if seen_master && terminal == "-t" => UnwrappedArgs {
            args: user_args.to_vec(),
            control_path,
        },
        _ => unchanged,
    }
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
    /// A profile without an id that connects where the command does, with its options: what
    /// ssh's own configuration says about the host still applies, as for an alias of it.
    pub fn profile(&self) -> Profile {
        Profile {
            name: self.destination.clone(),
            settings: ProfileSettings {
                host: Some(self.host.clone()),
                user: self.user.clone(),
                port: self.port,
                ..Default::default()
            },
            openssh_alias: Some(self.destination.clone()),
            ssh_options: self.connection_options(),
            ..Default::default()
        }
    }

    /// The options that say how to connect, for another connection to the same host: the
    /// command's options without those that belong to this one session alone, its terminal
    /// (`-t`, `-T`), having no command (`-N`) and its port forwards (`-L`, `-R`, `-D`),
    /// which another connection could not listen on again.
    pub fn connection_options(&self) -> Vec<String> {
        const SESSION_FLAGS: &str = "tTN";
        const FORWARDS: &str = "LRD";
        let mut kept = Vec::new();
        let mut words = self.options.iter();
        while let Some(word) = words.next() {
            let flags = word.trim_start_matches('-');
            let mut flags_kept = String::new();
            let mut value: Option<(char, String)> = None;
            for (at, flag) in flags.char_indices() {
                if OPTIONS_WITH_VALUE.contains(flag) {
                    let rest = &flags[at + flag.len_utf8()..];
                    let text = if rest.is_empty() {
                        words.next().cloned().unwrap_or_default()
                    } else {
                        rest.to_string()
                    };
                    value = Some((flag, text));
                    break;
                }
                if !SESSION_FLAGS.contains(flag) {
                    flags_kept.push(flag);
                }
            }
            if !flags_kept.is_empty() {
                kept.push(format!("-{flags_kept}"));
            }
            if let Some((flag, text)) = value
                && !FORWARDS.contains(flag)
            {
                kept.push(format!("-{flag}"));
                kept.push(text);
            }
        }
        kept
    }

    /// The arguments of another connection to the same host: [`Self::connection_options`]
    /// and the destination.
    pub fn connection_args(&self) -> Vec<String> {
        let mut args = self.connection_options();
        args.push(self.destination.clone());
        args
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

/// The control socket ssh's configuration names, out of what `ssh -G` printed: where a shared
/// connection listens, or would.
pub fn configured_control_path(ssh_g_output: &str) -> Option<String> {
    ssh_g_output
        .lines()
        .find_map(|line| line.trim().strip_prefix("controlpath "))
        .map(str::trim)
        .filter(|path| !path.is_empty() && *path != "none")
        .map(str::to_string)
}

/// The arguments of an ssh that makes, with `args` (those of the ssh in a tab, such as
/// [`TypedSsh::connection_args`]), a connection of its own listening at `control_path`, and
/// goes into the background once it has logged in: it stays until it is told to exit. What
/// ssh's configuration has a session do is left to that ssh: the ports it forwards, which a
/// second connection cannot listen on again, and its local command.
pub fn master_args(control_path: &str, args: &[String]) -> Vec<String> {
    let mut master = [
        "-f",
        "-N",
        "-o",
        "ControlMaster=yes",
        "-o",
        "ControlPersist=yes",
        "-o",
        "ClearAllForwardings=yes",
        "-o",
        "PermitLocalCommand=no",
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
