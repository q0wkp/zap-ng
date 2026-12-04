// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The hosts of `~/.ssh/config` as built-in profiles.
//!
//! Each alias named on a `Host` line becomes a read-only profile that shows what the
//! configuration says about it. Connecting to one names the alias, so ssh itself applies the
//! whole configuration, also what is not shown here.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::document::Profile;
use super::settings::{ForwardType, ForwardedPort, ProfileSettings};

/// The group the imported profiles are listed under.
pub const IMPORTED_GROUP_NAME: &str = "Imported from .ssh/config";

const MAX_INCLUDE_DEPTH: usize = 16;

/// The id of the profile read for `alias`.
pub fn imported_profile_id(alias: &str) -> String {
    let digest = Sha256::digest(alias.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("openssh-config:{hex}")
}

/// A block of the configuration: the settings under one `Host` line, or those before the
/// first.
#[derive(Debug, Default)]
struct Section {
    /// The pattern lists that must all match the host: the block's own `Host` line, and those
    /// of the blocks whose `Include` brought it in. A `Match` block holds `None`: it is never
    /// applied.
    conditions: Option<Vec<Vec<String>>>,
    /// The settings, keys in lower case.
    entries: Vec<(String, Vec<String>)>,
}

/// Splits a configuration line into its key and arguments. Arguments may be quoted, and the
/// key may be followed by `=`.
fn split_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let key_end = line
        .find(|ch: char| ch.is_whitespace() || ch == '=')
        .unwrap_or(line.len());
    let key = line[..key_end].to_lowercase();
    let rest = line[key_end..]
        .trim_start()
        .strip_prefix('=')
        .unwrap_or(&line[key_end..]);
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for ch in rest.trim().chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            ch if ch.is_whitespace() && !quoted => {
                if started {
                    arguments.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            ch => {
                current.push(ch);
                started = true;
            }
        }
    }
    if started {
        arguments.push(current);
    }
    Some((key, arguments))
}

/// Whether `text` matches a pattern with `*` and `?`.
fn glob_matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if let Some((star_p, star_t)) = star {
            p = star_p + 1;
            t = star_t + 1;
            star = Some((star_p, star_t + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|ch| *ch == '*')
}

/// Whether a `Host` line's patterns apply to `host`: one of them matches and no negated one
/// does.
fn patterns_match(patterns: &[String], host: &str) -> bool {
    let mut matched = false;
    for pattern in patterns {
        if let Some(negated) = pattern.strip_prefix('!') {
            if glob_matches(negated, host) {
                return false;
            }
        } else if glob_matches(pattern, host) {
            matched = true;
        }
    }
    matched
}

fn expand_tilde(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if path == "~" => home.to_path_buf(),
        None => PathBuf::from(path),
    }
}

/// The files an `Include` argument names, in order. A relative path is under `~/.ssh`.
fn include_targets(argument: &str, home: &Path) -> Vec<PathBuf> {
    let mut path = expand_tilde(argument, home);
    if path.is_relative() {
        path = home.join(".ssh").join(path);
    }
    let mut found = vec![PathBuf::new()];
    for component in path.components() {
        let name = component.as_os_str().to_string_lossy().to_string();
        let mut next = Vec::new();
        for base in &found {
            if name.contains(['*', '?']) {
                let Ok(entries) = std::fs::read_dir(base) else {
                    continue;
                };
                let mut names: Vec<String> = entries
                    .filter_map(|entry| entry.ok())
                    .map(|entry| entry.file_name().to_string_lossy().to_string())
                    .filter(|entry| glob_matches(&name, entry))
                    .collect();
                names.sort();
                next.extend(names.into_iter().map(|entry| base.join(entry)));
            } else {
                next.push(base.join(component));
            }
        }
        found = next;
    }
    found.into_iter().filter(|path| path.is_file()).collect()
}

fn read_sections(
    path: &Path,
    home: &Path,
    outer: &[Vec<String>],
    depth: usize,
    open: &mut HashSet<PathBuf>,
    sections: &mut Vec<Section>,
    aliases: &mut Vec<String>,
) {
    let Ok(content) = std::fs::read_to_string(path) else {
        return;
    };
    let key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if depth > MAX_INCLUDE_DEPTH || !open.insert(key.clone()) {
        return;
    }
    let mut conditions: Option<Vec<Vec<String>>> = Some(outer.to_vec());
    sections.push(Section {
        conditions: conditions.clone(),
        entries: Vec::new(),
    });
    for line in content.lines() {
        let Some((key, arguments)) = split_line(line) else {
            continue;
        };
        match key.as_str() {
            "host" => {
                for pattern in &arguments {
                    if !pattern.contains(['*', '?', '!']) && !aliases.contains(pattern) {
                        aliases.push(pattern.clone());
                    }
                }
                let mut all = outer.to_vec();
                all.push(arguments);
                conditions = Some(all);
                sections.push(Section {
                    conditions: conditions.clone(),
                    entries: Vec::new(),
                });
            }
            "match" => {
                conditions = None;
                sections.push(Section::default());
            }
            "include" => {
                let Some(inner) = conditions.clone() else {
                    continue;
                };
                for argument in &arguments {
                    for target in include_targets(argument, home) {
                        read_sections(&target, home, &inner, depth + 1, open, sections, aliases);
                    }
                }
                // What follows the Include belongs to the block it stands in.
                sections.push(Section {
                    conditions: conditions.clone(),
                    entries: Vec::new(),
                });
            }
            _ => {
                if let Some(section) = sections.last_mut() {
                    section.entries.push((key, arguments));
                }
            }
        }
    }
    open.remove(&key);
}

/// The settings that may be given more than once, each adding to the list.
const REPEATED_KEYS: [&str; 4] = [
    "identityfile",
    "localforward",
    "remoteforward",
    "dynamicforward",
];

/// What the configuration says for `host`: for each key the first value that applies, or all
/// of them for the keys that add up.
fn compute(sections: &[Section], host: &str) -> Vec<(String, Vec<String>)> {
    let mut values: Vec<(String, Vec<String>)> = Vec::new();
    for section in sections {
        let Some(conditions) = &section.conditions else {
            continue;
        };
        if !conditions
            .iter()
            .all(|patterns| patterns_match(patterns, host))
        {
            continue;
        }
        for (key, arguments) in &section.entries {
            let repeated = REPEATED_KEYS.contains(&key.as_str());
            if repeated || !values.iter().any(|(seen, _)| seen == key) {
                values.push((key.clone(), arguments.clone()));
            }
        }
    }
    values
}

fn yes(value: &str) -> bool {
    value.eq_ignore_ascii_case("yes")
}

/// Reads one end of a forward, `[bind:]port` or `host:port`, with an IPv6 address in brackets.
fn split_endpoint(text: &str) -> (String, Option<u16>) {
    match text.rsplit_once(':') {
        Some((host, port)) => (
            host.trim_start_matches('[')
                .trim_end_matches(']')
                .to_string(),
            port.parse().ok(),
        ),
        None => (String::new(), text.parse().ok()),
    }
}

fn forward(kind: ForwardType, arguments: &[String]) -> Option<ForwardedPort> {
    let (bind, port) = split_endpoint(arguments.first()?);
    let (target_address, target_port) = match (kind, arguments.get(1)) {
        (ForwardType::Dynamic, _) => (String::new(), 0),
        (_, Some(target)) => {
            let (address, port) = split_endpoint(target);
            (address, port.unwrap_or(22))
        }
        (_, None) => (String::new(), 22),
    };
    Some(ForwardedPort {
        kind,
        host: if bind.is_empty() {
            "127.0.0.1".into()
        } else {
            bind
        },
        port: port?,
        target_address,
        target_port,
        description: arguments.join(" "),
    })
}

fn profile_for(
    alias: &str,
    values: &[(String, Vec<String>)],
    home: &Path,
    local_user: &str,
) -> Profile {
    let mut settings = ProfileSettings {
        host: Some(alias.to_string()),
        user: Some(local_user.to_string()),
        ..Default::default()
    };
    let mut keys = Vec::new();
    let mut forwards = Vec::new();
    for (key, arguments) in values {
        let Some(first) = arguments.first() else {
            continue;
        };
        match key.as_str() {
            "hostname" => settings.host = Some(first.replace("%h", alias)),
            "user" => settings.user = Some(first.clone()),
            "port" => settings.port = first.parse().ok(),
            "forwardx11" => settings.x11 = Some(yes(first)),
            "forwardagent" => settings.agent_forward = Some(yes(first)),
            "serveraliveinterval" => {
                settings.keepalive_interval =
                    first.parse::<u32>().ok().map(|s| s.saturating_mul(1000));
            }
            "serveralivecountmax" => settings.keepalive_count_max = first.parse().ok(),
            "connecttimeout" => {
                settings.ready_timeout = first.parse::<u32>().ok().map(|s| s.saturating_mul(1000));
            }
            "proxyjump" if !first.eq_ignore_ascii_case("none") => {
                settings.jump_host = Some(imported_profile_id(first));
            }
            "proxycommand" if !first.eq_ignore_ascii_case("none") => {
                settings.proxy_command = Some(arguments.join(" "));
            }
            "identityfile" => {
                keys.push(expand_tilde(first, home).to_string_lossy().to_string());
            }
            "localforward" => forwards.extend(forward(ForwardType::Local, arguments)),
            "remoteforward" => forwards.extend(forward(ForwardType::Remote, arguments)),
            "dynamicforward" => forwards.extend(forward(ForwardType::Dynamic, arguments)),
            _ => {}
        }
    }
    if !keys.is_empty() {
        settings.private_keys = Some(keys);
    }
    if !forwards.is_empty() {
        settings.forwarded_ports = Some(forwards);
    }
    Profile {
        id: imported_profile_id(alias),
        name: format!("{alias} (.ssh/config)"),
        group: IMPORTED_GROUP_NAME.into(),
        settings,
        is_builtin: true,
        is_template: false,
        openssh_alias: Some(alias.to_string()),
        ..Default::default()
    }
}

/// The profiles for the aliases of the configuration at `config`, by alias. `home` is where
/// `~` points and `local_user` the login ssh uses where the configuration names none. A
/// missing or unreadable file gives no profile.
pub fn import_openssh_profiles(config: &Path, home: &Path, local_user: &str) -> Vec<Profile> {
    let mut sections = Vec::new();
    let mut aliases = Vec::new();
    read_sections(
        config,
        home,
        &[],
        0,
        &mut HashSet::new(),
        &mut sections,
        &mut aliases,
    );
    aliases.sort();
    aliases
        .iter()
        .map(|alias| profile_for(alias, &compute(&sections, alias), home, local_user))
        .collect()
}

/// The private keys ssh offers on its own: the `id_*` files of `~/.ssh` that are not public
/// halves.
pub fn default_private_keys(home: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(home.join(".ssh")) else {
        return Vec::new();
    };
    let mut keys: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            name.strip_prefix("id_").is_some_and(|rest| {
                !rest.is_empty() && rest.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
            })
        })
        .map(|entry| entry.path())
        .collect();
    keys.sort();
    keys
}

#[cfg(test)]
#[path = "openssh_tests.rs"]
mod tests;
