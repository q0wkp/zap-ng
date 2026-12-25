// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::fs::File;
use std::io::{Read as _, Write as _};
use std::path::Path;

use serde::Serialize;
use toml_edit::{Item, Table};

use crate::migrations::{ConfigFile, ConfigFiles};
use crate::progress::{Progress, FILES, SETTINGS};
use crate::ssh_hosts::parse_document;

/// Zap's directories and ZapNG's directory for the same, relative to the home directory. The
/// first is in the home directory on every system, the next three are Linux's, the last macOS's.
pub const DIRECTORIES: &[(&str, &str)] = &[
    (".zap", ".zap-ng"),
    (".config/zap", ".config/zap-ng"),
    (".local/share/zap", ".local/share/zap-ng"),
    (".local/state/zap", ".local/state/zap-ng"),
    (
        "Library/Application Support/dev.zap.Zap",
        "Library/Application Support/dev.q0wkp.zapng",
    ),
];

/// Files and directories that belong to a running Zap or to one machine's past, not to the
/// user's configuration.
fn is_left_behind(name: &str) -> bool {
    matches!(name, "logs" | "remote-server" | "plugins")
        || [".log", ".sock", ".lock", ".pid", ".dmp"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
        || name.contains(".log.")
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Files copied.
    pub files: u64,
    /// Settings moved from `settings.toml` to `zap-ng.toml`.
    pub settings_moved: u64,
    /// Settings whose value Zap wrote under a name of its own and ZapNG reads under another.
    pub settings_renamed: u64,
    /// Secrets copied in the keychain.
    pub secrets: u64,
    /// What could not be done. The rest of the import still went through.
    pub errors: Vec<String>,
}

/// The directories of a Zap install that exist under `home`.
pub fn detect(home: &Path) -> Vec<&'static str> {
    DIRECTORIES
        .iter()
        .map(|(zap, _)| *zap)
        .filter(|zap| home.join(zap).is_dir())
        .collect()
}

/// The file that holds the settings, in Zap and in ZapNG. The host copies it for the plugin.
const SETTINGS_FILE_NAME: &str = "settings.toml";
const ZAP_NG_FILE_NAME: &str = "zap-ng.toml";

/// The directory, in each of ZapNG's, that the files are copied to before any is put in place.
const STAGING_DIRECTORY: &str = ".zap-ng-import";

/// What copying a file and moving it into place take besides its bytes, and what the settings and
/// each secret take, in the bytes that could be copied meanwhile. Only the bar goes by it.
const FILE_SIZE: u64 = 64 * 1024;
const SETTINGS_SIZE: u64 = 1024 * 1024;
pub const SECRET_SIZE: u64 = 1024 * 1024;

/// How much there is to do for [`import_settings`], or with a `home` for [`import_files`] there,
/// as they report it.
pub fn import_size(home: Option<&Path>) -> u64 {
    let of_files: u64 = DIRECTORIES
        .iter()
        .filter_map(|(zap, _)| Some(home?.join(zap)))
        .map(|from| dir_size(&from, &|name| name == SETTINGS_FILE_NAME))
        .sum();
    of_files + SETTINGS_SIZE
}

/// What [`copy_dir`] and [`move_into_place`] report for a directory.
fn dir_size(from: &Path, is_left_out: &dyn Fn(&str) -> bool) -> u64 {
    let entries = std::fs::read_dir(from).into_iter().flatten().flatten();
    entries
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !is_left_behind(&name) && !is_left_out(&name)
        })
        .map(|entry| match entry.file_type() {
            Ok(file_type) if file_type.is_dir() => dir_size(&entry.path(), &|_| false),
            Ok(file_type) if file_type.is_file() => {
                entry.metadata().map_or(0, |metadata| metadata.len()) + 2 * FILE_SIZE
            }
            _ => 0,
        })
        .sum()
}

/// Copies Zap's directories under `home` to ZapNG's, and its settings as [`import_settings`]
/// does. The files are copied beside ZapNG's first and then moved into place together, which a
/// stop waits for: ZapNG has all of its own files or all of Zap's, whenever it is stopped.
pub fn import_files(
    home: &Path,
    config_files: &dyn ConfigFiles,
    settings_routes: &[(String, String)],
    settings_values: &[(String, String, String)],
    progress: &Progress,
) -> Report {
    let mut report = Report::default();
    progress.begin(FILES);
    remove_unfinished_import(home);
    let mut staged = Vec::new();
    for (zap, zap_ng) in DIRECTORIES {
        let from = home.join(zap);
        if from.is_dir() {
            let to = home.join(zap_ng);
            let staging = to.join(STAGING_DIRECTORY);
            copy_dir(
                &from,
                &staging,
                &|name| name == SETTINGS_FILE_NAME,
                &mut report,
                progress,
            );
            staged.push((staging, to));
        }
    }
    config_files.hold_stop(true);
    for (staging, to) in &staged {
        move_into_place(staging, to, &mut report, progress);
    }
    progress.begin(SETTINGS);
    copy_settings(config_files, settings_routes, settings_values, &mut report);
    progress.advance(SETTINGS_SIZE);
    config_files.hold_stop(false);
    remove_unfinished_import(home);
    report
}

/// Removes what an import that was stopped had copied and not yet put in place.
pub fn remove_unfinished_import(home: &Path) {
    for (_, zap_ng) in DIRECTORIES {
        let staging = home.join(zap_ng).join(STAGING_DIRECTORY);
        if staging.is_dir() {
            // What can't be removed is in nobody's way, and is tried again the next time.
            let _ = std::fs::remove_dir_all(staging);
        }
    }
}

/// Copies only Zap's settings to ZapNG's `settings.toml`, replacing what it holds: with the
/// values ZapNG reads, and with the settings that belong in `zap-ng.toml` moved there.
/// Everything else ZapNG has is left as it is.
pub fn import_settings(
    config_files: &dyn ConfigFiles,
    settings_routes: &[(String, String)],
    settings_values: &[(String, String, String)],
    progress: &Progress,
) -> Report {
    let mut report = Report::default();
    progress.begin(SETTINGS);
    config_files.hold_stop(true);
    copy_settings(config_files, settings_routes, settings_values, &mut report);
    config_files.hold_stop(false);
    progress.advance(SETTINGS_SIZE);
    report
}

fn copy_settings(
    config_files: &dyn ConfigFiles,
    routes: &[(String, String)],
    values: &[(String, String, String)],
    report: &mut Report,
) {
    let mut settings = match config_files.read(ConfigFile::ImportedSettings) {
        Ok(Some(settings)) => settings,
        Ok(None) => return,
        Err(error) => {
            report.errors.push(format!("Zap's {error}"));
            return;
        }
    };
    match rename_values(&settings, values) {
        Ok((renamed_settings, renamed)) => {
            settings = renamed_settings;
            report.settings_renamed = renamed;
        }
        Err(error) => report.errors.push(error),
    }
    let split = config_files
        .read(ConfigFile::ZapNg)
        .and_then(|zap_ng| split_settings(&settings, &zap_ng.unwrap_or_default(), routes))
        .and_then(|(settings, zap_ng, moved)| {
            if moved > 0 {
                config_files.replace(&[
                    (ConfigFile::ZapNg, zap_ng),
                    (ConfigFile::Settings, settings),
                ])?;
            }
            Ok(moved)
        });
    match split {
        Ok(moved) if moved > 0 => {
            report.files += 1;
            report.settings_moved = moved;
            return;
        }
        Ok(_) => {}
        Err(error) => report.errors.push(error),
    }
    // Nothing to move, or no way to: the settings ZapNG reads from `settings.toml` still come.
    match config_files.replace(&[(ConfigFile::Settings, settings)]) {
        Ok(()) => report.files += 1,
        Err(error) => report.errors.push(error),
    }
}

/// Copies what is in `from`, but for the names directly in it that `is_left_out` says.
fn copy_dir(
    from: &Path,
    to: &Path,
    is_left_out: &dyn Fn(&str) -> bool,
    report: &mut Report,
    progress: &Progress,
) {
    if let Err(error) = std::fs::create_dir_all(to) {
        report.errors.push(format!("{}: {error}", to.display()));
        return;
    }
    let entries = match std::fs::read_dir(from) {
        Ok(entries) => entries,
        Err(error) => {
            report.errors.push(format!("{}: {error}", from.display()));
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if is_left_behind(&name_text) || is_left_out(&name_text) {
            continue;
        }
        let (source, target) = (entry.path(), to.join(&name));
        // Links are not followed: what they point at may lie outside what was granted.
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            copy_dir(&source, &target, &|_| false, report, progress);
        } else if file_type.is_file() {
            let size = entry.metadata().map_or(0, |metadata| metadata.len());
            let begun_at = progress.done();
            if let Err(error) = copy_file(&source, &target, progress) {
                // Half a file is not put in place.
                let _ = std::fs::remove_file(&target);
                report.errors.push(format!("{}: {error}", source.display()));
            }
            // Also where it could not be copied: nothing more is done about it.
            progress.reach(begun_at + size + FILE_SIZE);
        }
    }
}

/// Copies a file and reports each piece, since one file, the database, may be most of it all.
fn copy_file(source: &Path, target: &Path, progress: &Progress) -> std::io::Result<()> {
    let (mut source, mut target) = (File::open(source)?, File::create(target)?);
    let mut piece = vec![0; 256 * 1024];
    loop {
        match source.read(&mut piece)? {
            0 => return Ok(()),
            length => {
                target.write_all(&piece[..length])?;
                progress.advance(length as u64);
            }
        }
    }
}

/// Moves the files under `staging` to the same place under `to`, over those that are there.
fn move_into_place(staging: &Path, to: &Path, report: &mut Report, progress: &Progress) {
    let entries = match std::fs::read_dir(staging) {
        Ok(entries) => entries,
        Err(error) => {
            report
                .errors
                .push(format!("{}: {error}", staging.display()));
            return;
        }
    };
    for entry in entries.flatten() {
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let result = if source.is_dir() {
            std::fs::create_dir_all(&target)
                .map(|()| move_into_place(&source, &target, report, progress))
        } else {
            let moved = move_file(&source, &target);
            progress.advance(FILE_SIZE);
            moved.map(|()| report.files += 1)
        };
        if let Err(error) = result {
            report.errors.push(format!("{}: {error}", target.display()));
        }
    }
}

fn move_file(source: &Path, target: &Path) -> std::io::Result<()> {
    // What a link leads to is written, and the link stays.
    if !target.is_symlink() && std::fs::rename(source, target).is_ok() {
        return Ok(());
    }
    std::fs::copy(source, target).map(|_| ())
}

/// Replaces, in the text of a `settings.toml`, the values Zap wrote under a name of its own:
/// each entry of `values` is a setting's path, the value Zap wrote and the value ZapNG reads.
/// A setting that holds anything else is left as it is. Returns the text and how many changed.
pub fn rename_values(
    settings: &str,
    values: &[(String, String, String)],
) -> Result<(String, u64), String> {
    let mut document = parse_document(settings, SETTINGS_FILE_NAME)?;
    let mut renamed = 0;
    for (path, from, to) in values {
        let path: Vec<&str> = path.split('.').collect();
        let Some(item) = get_mut(document.as_table_mut(), &path) else {
            continue;
        };
        let Some(value) = item.as_value_mut() else {
            continue;
        };
        if value.as_str() != Some(from) {
            continue;
        }
        // The comment and spacing around the value stay.
        let decor = value.decor().clone();
        *value = toml_edit::Value::from(to.as_str());
        *value.decor_mut() = decor;
        renamed += 1;
    }
    Ok((document.to_string(), renamed))
}

fn get_mut<'a>(table: &'a mut Table, path: &[&str]) -> Option<&'a mut Item> {
    let (first, rest) = path.split_first()?;
    let item = table.get_mut(first)?;
    if rest.is_empty() {
        return Some(item);
    }
    get_mut(item.as_table_mut()?, rest)
}

/// Moves the routed settings out of the text of a `settings.toml` into the text of a
/// `zap-ng.toml`, each to its path there, and returns both texts and how many were moved.
/// Tables the move leaves empty are removed; everything else of `settings.toml` is kept as it is.
pub fn split_settings(
    settings: &str,
    zap_ng: &str,
    routes: &[(String, String)],
) -> Result<(String, String, u64), String> {
    let mut settings = parse_document(settings, SETTINGS_FILE_NAME)?;
    let mut zap_ng = parse_document(zap_ng, ZAP_NG_FILE_NAME)?;
    let mut moved = 0;
    for (from, to) in routes {
        let from: Vec<&str> = from.split('.').collect();
        let Some(value) = take(settings.as_table_mut(), &from) else {
            continue;
        };
        let to: Vec<&str> = to.split('.').collect();
        put(zap_ng.as_table_mut(), &to, value)
            .map_err(|error| format!("{ZAP_NG_FILE_NAME}: {error}"))?;
        moved += 1;
    }
    let mut settings = settings.to_string();
    if moved > 0 {
        // A table removed from the top leaves its blank line behind.
        settings = settings.trim_start().to_owned();
    }
    Ok((settings, zap_ng.to_string(), moved))
}

/// Removes the item at `path`, and the tables this leaves empty.
fn take(table: &mut Table, path: &[&str]) -> Option<Item> {
    let (first, rest) = path.split_first()?;
    if rest.is_empty() {
        return table.remove(first);
    }
    let child = table.get_mut(first)?.as_table_mut()?;
    let item = take(child, rest);
    if item.is_some() && child.is_empty() {
        table.remove(first);
    }
    item
}

/// Puts `item` at `path`, creating the tables on the way.
fn put(table: &mut Table, path: &[&str], item: Item) -> Result<(), String> {
    let Some((first, rest)) = path.split_first() else {
        return Err("empty path".to_owned());
    };
    if rest.is_empty() {
        table.insert(first, item);
        return Ok(());
    }
    let child = table.entry(first).or_insert_with(|| {
        let mut child = Table::new();
        // No header of its own for a table that only holds other tables.
        child.set_implicit(true);
        Item::Table(child)
    });
    match child.as_table_mut() {
        Some(child) => put(child, rest, item),
        None => Err(format!("{first} is not a table")),
    }
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
