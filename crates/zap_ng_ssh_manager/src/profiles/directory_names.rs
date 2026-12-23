// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The names of the profiles' directories. The plugin that converts the profiles file of an
//! earlier version compiles this file too, so that it names the directories the same way: it
//! uses nothing but the standard library.

use std::collections::BTreeSet;
use std::path::Path;

/// The longest name a profile's directory gets, in bytes.
const DIRECTORY_NAME_LIMIT: usize = 100;

/// The name of the directory of a profile named `name`, before a number is added to tell
/// it from another profile's: the name without what a file system refuses.
pub fn directory_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            ch if ch.is_control() => '-',
            ch => ch,
        })
        .collect();
    let cleaned = cleaned
        .trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .trim();
    let mut end = cleaned.len().min(DIRECTORY_NAME_LIMIT);
    while !cleaned.is_char_boundary(end) {
        end -= 1;
    }
    let cut = cleaned[..end].trim_end();
    if cut.is_empty() {
        "profile".to_string()
    } else {
        cut.to_string()
    }
}

/// `desired`, or `desired` with the first number from 2 that makes a name not in `taken`.
pub fn free_name(desired: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(&desired.to_lowercase()) {
        return desired.to_string();
    }
    (2u32..)
        .map(|number| format!("{desired}-{number}"))
        .find(|name| !taken.contains(&name.to_lowercase()))
        .unwrap_or_else(|| desired.to_string())
}

/// Makes a new directory in `directory` named `desired`, or with a number after it, and
/// returns its name. `taken` are the names in use, in lower case.
pub fn create_free_directory(
    directory: &Path,
    desired: &str,
    taken: &mut BTreeSet<String>,
) -> std::io::Result<String> {
    std::fs::create_dir_all(directory)?;
    loop {
        let name = free_name(desired, taken);
        taken.insert(name.to_lowercase());
        match std::fs::create_dir(directory.join(&name)) {
            Ok(()) => return Ok(name),
            // A file system that takes two spellings for one name knows it is there.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}
