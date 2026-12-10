// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Quick connect: an address typed into the profile selector, connected to without a stored
//! profile.

use super::document::{Profile, ResolvedProfile};
use super::settings::ProfileSettings;

/// Reads `[user@]host[:port]` into a profile without an id, named after the text. The user is
/// what stands before the last `@`; an IPv6 address takes a port only in brackets
/// (`[::1]:2222`). `None` when no host is left.
pub fn parse_quick_connect(query: &str) -> Option<Profile> {
    let query = query.trim();
    let (user, mut host) = match query.rfind('@') {
        Some(at) => (Some(&query[..at]), &query[at + 1..]),
        None => (None, query),
    };
    let mut port = None;
    if let Some(open) = host.find('[') {
        let close = host[open..].find(']')? + open;
        if let Some(text) = host[close + 1..].strip_prefix(':') {
            port = Some(text.parse::<u16>().ok()?);
        }
        host = &host[open + 1..close];
    } else if host.matches(':').count() == 1 {
        let (name, text) = host.split_once(':')?;
        port = Some(text.parse::<u16>().ok()?);
        host = name;
    }
    if host.is_empty() || host.chars().any(char::is_whitespace) {
        return None;
    }
    Some(Profile {
        name: query.to_string(),
        settings: ProfileSettings {
            host: Some(host.to_string()),
            user: user.filter(|user| !user.is_empty()).map(str::to_string),
            port,
            ..Default::default()
        },
        ..Default::default()
    })
}

/// The address that connects to the profile's host as quick connect reads it: the user left
/// out when it is root, the port when it is 22.
pub fn quick_connect_string(profile: &ResolvedProfile) -> String {
    let settings = &profile.settings;
    let mut text = String::new();
    if !settings.user.is_empty() && settings.user != "root" {
        text.push_str(&settings.user);
        text.push('@');
    }
    if settings.host.contains(':') {
        text.push_str(&format!("[{}]", settings.host));
    } else {
        text.push_str(&settings.host);
    }
    if settings.port != 22 {
        text.push_str(&format!(":{}", settings.port));
    }
    text
}

#[cfg(test)]
#[path = "quick_connect_tests.rs"]
mod tests;
