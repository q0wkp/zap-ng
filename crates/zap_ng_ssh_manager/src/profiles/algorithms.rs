// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The algorithms the local ssh supports, as the profile editor offers them.

use std::process::Stdio;
use std::sync::OnceLock;

use command::blocking::Command;

/// The algorithms of each kind that the local ssh supports, in the order ssh lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalAlgorithms {
    pub kex: Vec<String>,
    pub host_key: Vec<String>,
    pub cipher: Vec<String>,
    pub hmac: Vec<String>,
    pub compression: Vec<String>,
}

/// The names in the output of `ssh -Q <kind>`: one a line, without blanks or repeats.
pub fn parse_algorithm_list(output: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in output.lines() {
        let name = line.trim();
        if name.is_empty() || name.contains(char::is_whitespace) {
            continue;
        }
        if !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// What `ssh -Q <kind>` lists; nothing when ssh cannot be run or does not know the kind.
fn query(kind: &str) -> Vec<String> {
    let output = Command::new("ssh")
        .args(["-Q", kind])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match output {
        Ok(output) if output.status.success() => {
            parse_algorithm_list(&String::from_utf8_lossy(&output.stdout))
        }
        Ok(_) => Vec::new(),
        Err(error) => {
            log::warn!("ssh profiles: could not ask ssh for its {kind} algorithms: {error}");
            Vec::new()
        }
    }
}

/// The algorithms of the local ssh. The first call runs ssh five times and waits for it, so it
/// belongs off the main thread; later calls return what the first one read.
pub fn local_algorithms() -> &'static LocalAlgorithms {
    static ALGORITHMS: OnceLock<LocalAlgorithms> = OnceLock::new();
    ALGORITHMS.get_or_init(|| {
        let mut compression = query("compression");
        if compression.is_empty() {
            // ssh before 7.9 cannot list them; these two it has always had.
            compression = vec!["none".to_string(), "zlib@openssh.com".to_string()];
        }
        LocalAlgorithms {
            kex: query("kex"),
            host_key: query("key"),
            cipher: query("cipher"),
            hmac: query("mac"),
            compression,
        }
    })
}

#[cfg(test)]
#[path = "algorithms_tests.rs"]
mod tests;
