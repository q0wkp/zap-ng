// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The configuration files the application names itself, read and written for a plugin.
//!
//! Users keep these files as links into a repository of theirs, which the directories a plugin
//! is given do not reach. So the plugin says which file it means and the application follows the
//! link: the link stays, and what it leads to is changed. A plugin never names a path here, and
//! no error tells it one.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read as _, Seek as _, Write as _};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, fchown};
use std::path::{Path, PathBuf};

use crate::host::ConfigFile;

/// Where the files are on this machine, or would be.
#[derive(Clone, Debug)]
pub struct ConfigPaths {
    /// The application's `settings.toml`.
    pub settings: PathBuf,
    /// The application's `zap-ng.toml`.
    pub zap_ng: PathBuf,
    /// The file that held every SSH profile in earlier versions, which is only read.
    pub ssh_profiles: PathBuf,
    /// The file beside the SSH profiles that holds what they share.
    pub ssh_manager: PathBuf,
    /// The `settings.toml` of the application an import takes them from, which is only read.
    pub imported_settings: PathBuf,
}

/// How a file is given its new text.
enum Way {
    /// The text is written already, at this path beside the file, and is moved over it.
    Move(PathBuf),
    /// The file is written over, where moving another in its place is not possible or would
    /// give it to another user.
    InPlace,
}

struct Prepared<'a> {
    name: String,
    /// The file itself, not a link to it.
    target: PathBuf,
    text: &'a str,
    way: Way,
}

impl ConfigPaths {
    fn path(&self, file: ConfigFile) -> &Path {
        match file {
            ConfigFile::Settings => &self.settings,
            ConfigFile::ZapNg => &self.zap_ng,
            ConfigFile::SshProfiles => &self.ssh_profiles,
            ConfigFile::SshManager => &self.ssh_manager,
            ConfigFile::ImportedSettings => &self.imported_settings,
        }
    }

    /// The text of `file`; `None` where there is none. A link that leads nowhere is an error:
    /// the file it stands for may be on a disk that is not there now.
    pub(crate) fn read(&self, file: ConfigFile) -> Result<Option<String>, String> {
        let path = self.path(file);
        let name = file_name(path);
        match fs::metadata(path) {
            Ok(metadata) if !metadata.is_file() => return Err(format!("{name} is not a file")),
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return if path.is_symlink() {
                    Err(format!("{name} is a link to a file that does not exist"))
                } else {
                    Ok(None)
                };
            }
            Err(error) => return Err(format!("{name}: {error}")),
        }
        let bytes = fs::read(path).map_err(|error| format!("{name}: {error}"))?;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| format!("{name} is not valid UTF-8 text"))
    }

    /// When `file` was last modified, in seconds since 1970; `None` where it is not there.
    pub(crate) fn modified(&self, file: ConfigFile) -> Option<u64> {
        let modified = fs::metadata(self.path(file)).ok()?.modified().ok()?;
        let since_epoch = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(since_epoch.as_secs())
    }

    /// Gives each of `files` its text, in this order, once all of them are known to be
    /// writable. A file keeps its owner and permissions, and a link to it stays a link.
    pub(crate) fn replace(&self, files: &[(ConfigFile, String)]) -> Result<(), String> {
        let mut prepared: Vec<Prepared> = Vec::new();
        let mut result = Ok(());
        for (file, text) in files {
            result = self
                .prepare(*file, text, &prepared)
                .map(|new| prepared.push(new));
            if result.is_err() {
                break;
            }
        }
        for file in &prepared {
            if result.is_ok() {
                result = file
                    .finish()
                    .map_err(|error| format!("{} can't be written: {error}", file.name));
            }
            if result.is_err() {
                file.discard();
            }
        }
        result
    }

    fn prepare<'a>(
        &self,
        file: ConfigFile,
        text: &'a str,
        others: &[Prepared],
    ) -> Result<Prepared<'a>, String> {
        let path = self.path(file);
        let name = file_name(path);
        match file {
            ConfigFile::ImportedSettings => {
                return Err(format!("the imported {name} is only read"));
            }
            ConfigFile::SshProfiles => return Err(format!("{name} is only read")),
            ConfigFile::Settings | ConfigFile::ZapNg | ConfigFile::SshManager => {}
        }
        let failed = |error: io::Error| format!("{name} can't be written: {error}");
        let target = target_of(path).map_err(failed)?;
        if let Some(other) = others.iter().find(|other| other.target == target) {
            return Err(format!("{name} and {} are the same file", other.name));
        }
        let way = prepare_way(&target, text).map_err(failed)?;
        Ok(Prepared {
            name,
            target,
            text,
            way,
        })
    }

    /// Removes what a [`Self::replace`] that was stopped left beside the files.
    pub(crate) fn remove_unfinished(&self) {
        for path in [&self.settings, &self.zap_ng, &self.ssh_manager] {
            if let Ok(target) = target_of(path) {
                let _ = fs::remove_file(unfinished_path(&target));
            }
        }
    }
}

impl Prepared<'_> {
    fn finish(&self) -> io::Result<()> {
        match &self.way {
            Way::Move(unfinished) => fs::rename(unfinished, &self.target).or_else(|_| {
                // A file that is a mount point can't be replaced.
                write_in_place(&self.target, self.text)?;
                fs::remove_file(unfinished)
            }),
            Way::InPlace => write_in_place(&self.target, self.text),
        }
    }

    fn discard(&self) {
        if let Way::Move(unfinished) = &self.way {
            let _ = fs::remove_file(unfinished);
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The file `path` leads to through any links, also where that file does not exist yet.
fn target_of(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        result => return result,
    }
    // Links in a circle are another error, so this ends.
    let mut path = path.to_owned();
    while let Ok(link) = fs::read_link(&path) {
        path = path.parent().unwrap_or(Path::new("/")).join(link);
    }
    Ok(path)
}

/// Where the new text of `target` is until it is whole. The name is always the same, so that
/// what a run that was stopped left is found.
fn unfinished_path(target: &Path) -> PathBuf {
    target.with_file_name(format!(".{}.zap-ng-unfinished", file_name(target)))
}

fn prepare_way(target: &Path, text: &str) -> io::Result<Way> {
    let existing = match fs::metadata(target) {
        Ok(metadata) if !metadata.is_file() => return Err(io::Error::other("it is not a file")),
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if let Some(directory) = target.parent() {
                fs::create_dir_all(directory)?;
            }
            None
        }
        Err(error) => return Err(error),
    };
    if existing.is_some() {
        // Moving another file in its place would also change one that is not to be written.
        File::options().write(true).open(target)?;
    }

    let unfinished = unfinished_path(target);
    let _ = fs::remove_file(&unfinished);
    let mut file = match File::options()
        .write(true)
        .create_new(true)
        // A new file is the user's alone; one that was there gives its permissions below.
        .mode(0o600)
        .open(&unfinished)
    {
        Ok(file) => file,
        // A directory in which no file can be made.
        Err(_) if existing.is_some() => return Ok(Way::InPlace),
        Err(error) => return Err(error),
    };
    let written = file.write_all(text.as_bytes()).and_then(|()| {
        if let Some(existing) = &existing {
            if fchown(&file, Some(existing.uid()), Some(existing.gid())).is_err() {
                return Ok(false);
            }
            file.set_permissions(existing.permissions())?;
        }
        file.sync_all()?;
        Ok(true)
    });
    match written {
        Ok(true) => Ok(Way::Move(unfinished)),
        // Only another user can own such a file.
        Ok(false) => {
            fs::remove_file(&unfinished)?;
            Ok(Way::InPlace)
        }
        Err(error) => {
            let _ = fs::remove_file(&unfinished);
            Err(error)
        }
    }
}

/// Writes over the file at `target`, and puts its text back should the disk be full. Only a
/// crash in the middle leaves a mixture.
fn write_in_place(target: &Path, text: &str) -> io::Result<()> {
    let mut file = File::options().read(true).write(true).open(target)?;
    let mut before = Vec::new();
    file.read_to_end(&mut before)?;
    let mut write = |bytes: &[u8]| {
        file.rewind()?;
        file.write_all(bytes)?;
        file.set_len(bytes.len() as u64)?;
        file.sync_all()
    };
    write(text.as_bytes()).inspect_err(|_| {
        let _ = write(&before);
    })
}

#[cfg(test)]
#[path = "config_files_tests.rs"]
mod tests;
