// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Accepting a host key for one connection only. ssh records a key the moment its question
//! is answered with `yes`, and has no answer that accepts without recording. So the key is
//! accepted, and the line ssh then adds to the user's known hosts file is taken out again:
//! the connection under way has already checked the key, and the next one asks anew.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use command::blocking::Command;
use instant::Instant;
use sha2::{Digest, Sha256};

use super::prompts::ChangedHostKey;

/// The files ssh records new host keys in, read from what `ssh -G` printed: the value of
/// `UserKnownHostsFile`, or ssh's default when the output does not say.
pub fn known_hosts_files(ssh_g_output: &str, home: &Path) -> Vec<PathBuf> {
    let configured = ssh_g_output.lines().find_map(|line| {
        let (name, value) = line.trim().split_once(char::is_whitespace)?;
        name.eq_ignore_ascii_case("userknownhostsfile")
            .then(|| value.trim().to_string())
    });
    let value = configured.unwrap_or_else(|| "~/.ssh/known_hosts ~/.ssh/known_hosts2".to_string());
    value
        .split_whitespace()
        .filter_map(|file| {
            let file = file.replace("%d", &home.to_string_lossy());
            if file == "none" || file.contains('%') {
                // A token only ssh can fill in, or no file at all.
                return None;
            }
            Some(match file.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => PathBuf::from(file),
            })
        })
        .collect()
}

/// The known hosts files of the ssh started with `ssh_args`, asked of ssh itself; ssh's
/// default ones when there are no arguments or ssh cannot say.
pub fn user_known_hosts_files(ssh_args: Option<&[String]>) -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let output = ssh_args.and_then(|args| {
        Command::new("ssh")
            .arg("-G")
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
    });
    let text = output
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    known_hosts_files(&text, &home)
}

/// The fingerprint of the key on a known hosts line, as ssh prints it (`SHA256:...`).
pub fn key_fingerprint(line: &str) -> Option<String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    // `[@marker] hosts keytype key [comment]`: every key's encoding starts with the length
    // of its type's name, which is `AAAA` in base64.
    let key = line
        .split_whitespace()
        .skip(1)
        .find(|field| field.starts_with("AAAA"))?;
    let bytes = STANDARD.decode(key).ok()?;
    Some(format!(
        "SHA256:{}",
        STANDARD_NO_PAD.encode(Sha256::digest(bytes))
    ))
}

/// A key a known hosts file holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownKey {
    /// The key's type as ssh names it in its messages (`ED25519`, `ECDSA`, `RSA`).
    pub key_type: String,
    /// The fingerprint as ssh prints it (`SHA256:...`).
    pub fingerprint: String,
}

/// The name ssh's messages give the type of a key, from the algorithm a known hosts line
/// names (`ssh-ed25519` is `ED25519`).
pub fn key_type_name(algorithm: &str) -> String {
    let security_key = algorithm.starts_with("sk-");
    let base = if algorithm.contains("mldsa44-ed25519") {
        // OpenSSH's composite of both, since 10.4.
        "MLDSA44-ED25519".to_string()
    } else if algorithm.contains("ed25519") {
        "ED25519".to_string()
    } else if algorithm.contains("ecdsa") {
        "ECDSA".to_string()
    } else if algorithm.contains("rsa") {
        "RSA".to_string()
    } else if algorithm.contains("dss") {
        "DSA".to_string()
    } else {
        return algorithm.to_uppercase();
    };
    if security_key {
        format!("{base}-SK")
    } else {
        base
    }
}

/// The key on line `line` of a known hosts file, the first line being 1, as ssh counts
/// when it names the line of a key that no longer matches.
pub fn known_key_on_line(contents: &str, line: usize) -> Option<KnownKey> {
    let text = contents.lines().nth(line.checked_sub(1)?)?;
    let fingerprint = key_fingerprint(text)?;
    let fields: Vec<&str> = text.split_whitespace().collect();
    let key = fields.iter().position(|field| field.starts_with("AAAA"))?;
    let algorithm = fields.get(key.checked_sub(1)?)?;
    Some(KnownKey {
        key_type: key_type_name(algorithm),
        fingerprint,
    })
}

/// `contents` without line `line` (the first being 1), when that line holds the key with
/// `fingerprint`; `None` when it holds another key or none, as after the file changed.
pub fn without_key_on_line(contents: &str, line: usize, fingerprint: &str) -> Option<String> {
    let index = line.checked_sub(1)?;
    let mut removed = false;
    let mut kept = String::with_capacity(contents.len());
    for (number, text) in contents.split_inclusive('\n').enumerate() {
        let content = text.trim_end_matches(['\n', '\r']);
        if number == index && key_fingerprint(content).as_deref() == Some(fingerprint) {
            removed = true;
        } else {
            kept.push_str(text);
        }
    }
    removed.then_some(kept)
}

/// The key ssh knew for the host of `changed` until now, read from the line ssh named.
pub fn last_known_key(changed: &ChangedHostKey) -> Option<KnownKey> {
    let contents = std::fs::read_to_string(&changed.known_hosts_file).ok()?;
    known_key_on_line(&contents, changed.line)
}

/// The arguments of the `ssh-keygen` that takes every key of the host of `changed` out of
/// the file that holds the one ssh refused.
pub fn forget_host_args(changed: &ChangedHostKey) -> Vec<String> {
    vec![
        "-R".to_string(),
        changed.host.clone(),
        "-f".to_string(),
        changed.known_hosts_file.clone(),
    ]
}

/// Forgets the key known for the host of `changed`, so that ssh connects to it again and
/// asks about the key the host has now. The host's keys are removed as `ssh-keygen -R`
/// removes them, which also finds a host whose name the file holds hashed; where the line
/// ssh named still holds `known` afterwards (the file names the host another way, or
/// `ssh-keygen` could not run), that line is removed too.
pub fn forget_changed_host_key(
    changed: &ChangedHostKey,
    known: Option<&KnownKey>,
) -> Result<(), String> {
    let ran = Command::new("ssh-keygen")
        .args(forget_host_args(changed))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    let ssh_keygen = match ran {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => Err(String::from_utf8_lossy(&output.stderr).trim().to_string()),
        Err(error) => Err(error.to_string()),
    };
    let path = Path::new(&changed.known_hosts_file);
    let line_removed = known
        .and_then(|known| {
            let now = std::fs::read_to_string(path).ok()?;
            without_key_on_line(&now, changed.line, &known.fingerprint)
        })
        .map(|kept| replace_file(path, &kept).map_err(|error| error.to_string()));
    match (ssh_keygen, line_removed) {
        (_, Some(Ok(()))) | (Ok(()), None) => Ok(()),
        (_, Some(Err(error))) | (Err(error), None) => Err(error),
    }
}

/// `now` without the lines that were added since `before` and hold the key with
/// `fingerprint`; `None` when there is no such line. A fingerprint that is not a SHA-256
/// one (ssh set to print MD5) cannot be compared, so every added key line counts.
pub fn without_added_key(before: &str, now: &str, fingerprint: &str) -> Option<String> {
    let known: HashSet<&str> = before.lines().collect();
    let comparable = fingerprint.starts_with("SHA256:");
    let mut removed = false;
    let mut kept = String::with_capacity(now.len());
    for line in now.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let added = !known.contains(content);
        let holds_key = match key_fingerprint(content) {
            Some(found) => !comparable || found == fingerprint,
            None => false,
        };
        if added && holds_key {
            removed = true;
        } else {
            kept.push_str(line);
        }
    }
    removed.then_some(kept)
}

/// Replaces the contents of `path` in one step, keeping its permissions and, where it is
/// a link, the link.
fn replace_file(path: &Path, contents: &str) -> std::io::Result<()> {
    let target = std::fs::canonicalize(path)?;
    let directory = target.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(contents.as_bytes())?;
    file.as_file()
        .set_permissions(std::fs::metadata(&target)?.permissions())?;
    file.persist(&target).map_err(|error| error.error)?;
    Ok(())
}

/// A host key accepted for one connection: made before ssh is told `yes`, it remembers
/// what the known hosts files held, and afterwards removes what ssh added for the key.
#[derive(Clone, Debug)]
pub struct OneTimeHostKey {
    fingerprint: String,
    /// Each file with what it held before the answer; empty for a file not there yet.
    files: Vec<(PathBuf, String)>,
}

impl OneTimeHostKey {
    pub fn watch(files: Vec<PathBuf>, fingerprint: &str) -> Self {
        let files = files
            .into_iter()
            .map(|path| {
                let before = std::fs::read_to_string(&path).unwrap_or_default();
                (path, before)
            })
            .collect();
        Self {
            fingerprint: fingerprint.to_string(),
            files,
        }
    }

    /// Removes the key where ssh has added it by now. Whether a line was removed.
    pub fn forget(&self) -> bool {
        let mut removed = false;
        for (path, before) in &self.files {
            let Ok(now) = std::fs::read_to_string(path) else {
                continue;
            };
            let Some(kept) = without_added_key(before, &now, &self.fingerprint) else {
                continue;
            };
            match replace_file(path, &kept) {
                Ok(()) => removed = true,
                Err(error) => log::warn!(
                    "ssh profiles: could not remove a host key accepted once from {}: {error}",
                    path.display()
                ),
            }
        }
        removed
    }

    /// Waits up to `timeout` for ssh to record the key, looking every `interval`, and
    /// removes it. Whether a line was removed.
    pub fn forget_within(&self, timeout: Duration, interval: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.forget() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(interval);
        }
    }
}

#[cfg(test)]
#[path = "known_hosts_tests.rs"]
mod tests;
