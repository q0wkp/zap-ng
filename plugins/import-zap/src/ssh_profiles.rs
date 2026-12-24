// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Migration 1: the SSH profiles, from the one file `ssh-profiles.toml` into the directory
//! `ssh/`, where each profile has a directory of its own and `manager.toml` holds the rest.
//!
//! The tables are moved as they stand, whatever keys they hold: this does not know the
//! settings of a profile, so a later change to them is a later migration's and leaves this one
//! as it is.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Write as _;
use std::path::Path;

use toml_edit::{DocumentMut, Item, Table, Value};

use crate::directory_names::{create_free_directory, directory_name};
use crate::migrations::{ConfigFile, ConfigFiles, Work};
use crate::ssh_hosts::first_directory;

/// The directories that hold ZapNG's settings: Linux's, and macOS's.
pub(crate) const CONFIG_DIRECTORIES: &[&str] = &[".config/zap-ng", ".zap-ng"];

pub(crate) const SINGLE_FILE: &str = "ssh-profiles.toml";
/// What the single file is kept as once it was converted.
const BACKUP_FILE: &str = "ssh-profiles.toml.bak";
pub(crate) const DIRECTORY: &str = "ssh";
/// The directory until it is whole.
pub(crate) const UNFINISHED_DIRECTORY: &str = "ssh.migrating";

pub fn split_single_file(work: &mut Work) -> Result<(), String> {
    let machine = work.machine;
    let config = first_directory(machine.home, CONFIG_DIRECTORIES);
    convert(&config, machine.config_files)
}

/// Whether the single file is in the configuration directory `config`, or a link that stands for
/// it, wherever that leads.
pub(crate) fn has_single_file(config: &Path) -> bool {
    config.join(SINGLE_FILE).symlink_metadata().is_ok()
}

/// Converts the single file in the configuration directory `config`, if there is one: the new
/// directory is written whole under another name, then moved into place and the single file
/// renamed, which a stop waits for. Where the directory is in place already the file was converted
/// before, and only renaming it may be left to do. Of a link, the link is renamed and what it
/// leads to stays.
fn convert(config: &Path, files: &dyn ConfigFiles) -> Result<(), String> {
    let directory = config.join(DIRECTORY);
    let unfinished = config.join(UNFINISHED_DIRECTORY);
    let failed = |what: &str, error: std::io::Error| format!("{what}: {error}");

    // What a conversion that was stopped left behind.
    if unfinished.exists() {
        std::fs::remove_dir_all(&unfinished)
            .map_err(|error| failed(UNFINISHED_DIRECTORY, error))?;
    }
    if !directory.exists() {
        let Some(text) = files.read(ConfigFile::SshProfiles)? else {
            return Ok(());
        };
        let (manager, profiles) = split(&text)?;
        let written = write(&unfinished, &manager, profiles).and_then(|()| {
            files.hold_stop(true);
            std::fs::rename(&unfinished, &directory)
        });
        if let Err(error) = written {
            files.hold_stop(false);
            let _ = std::fs::remove_dir_all(&unfinished);
            return Err(failed(DIRECTORY, error));
        }
    }
    // The file is not read again under either name; an earlier backup is not replaced. Where
    // it can't be renamed it stays under its name, and the profiles are in place all the same.
    let backup = config.join(BACKUP_FILE);
    if has_single_file(config) && backup.symlink_metadata().is_err() {
        let _ = std::fs::rename(config.join(SINGLE_FILE), backup);
    }
    files.hold_stop(false);
    Ok(())
}

/// The text of `manager.toml`, and the table of each profile, from the text of the single file.
fn split(text: &str) -> Result<(String, Vec<Table>), String> {
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error| parse_error(SINGLE_FILE, text, &error))?;
    let not_a_list = || format!("{SINGLE_FILE}: profiles is not a list of tables");
    let mut profiles: Vec<Table> = match document.remove("profiles") {
        None => Vec::new(),
        Some(Item::ArrayOfTables(profiles)) => profiles.into_iter().collect(),
        Some(Item::Value(Value::Array(profiles))) => profiles
            .into_iter()
            .map(|profile| match profile {
                Value::InlineTable(profile) => Ok(profile.into_table()),
                _ => Err(not_a_list()),
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(not_a_list()),
    };
    // Two profiles of one id can't both be kept under it. One without gets an id of its own
    // when it is read.
    let mut ids = BTreeSet::new();
    for profile in &mut profiles {
        let id = profile.get("id").and_then(Item::as_str).map(str::to_owned);
        if id.is_some_and(|id| !ids.insert(id)) {
            profile.remove("id");
        }
    }
    Ok((document.to_string(), profiles))
}

/// Where in the file `name` it can't be read, and why, without quoting the line, which may hold a
/// secret.
pub(crate) fn parse_error(name: &str, text: &str, error: &toml_edit::TomlError) -> String {
    let message = error.message().trim_end();
    match error.span() {
        Some(span) => {
            let line = text.as_bytes()[..span.start.min(text.len())]
                .iter()
                .filter(|byte| **byte == b'\n')
                .count()
                + 1;
            format!("{name}, line {line}: {message}")
        }
        None => format!("{name}: {message}"),
    }
}

fn write(directory: &Path, manager: &str, profiles: Vec<Table>) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    write_file(&directory.join("manager.toml"), manager)?;
    let directory = directory.join("profiles");
    let mut taken = BTreeSet::new();
    for profile in profiles {
        let name = profile.get("name").and_then(Item::as_str).unwrap_or("");
        let name = create_free_directory(&directory, &directory_name(name), &mut taken)?;
        write_file(
            &directory.join(name).join("profile.toml"),
            DocumentMut::from(profile).to_string().trim_start(),
        )?;
    }
    Ok(())
}

/// Writes a new file through to the disk, so that the directory is not moved into place before
/// what it holds.
pub(crate) fn write_file(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
#[path = "ssh_profiles_tests.rs"]
mod tests;
