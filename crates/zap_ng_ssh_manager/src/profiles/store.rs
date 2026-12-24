// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Reading and writing the profiles and the state file, all TOML.
//!
//! The profiles live in a directory, `ssh/` in the configuration directory: the options,
//! defaults, groups and shared credentials in `manager.toml`, and each profile in a
//! directory of its own under `profiles/`, named after it, holding its `profile.toml` and
//! its memory file. A profile is told by the id in its file, never by its directory's
//! name. A host of `~/.ssh/config` has only a memory file, under `openssh/`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::os::unix::fs::{MetadataExt as _, fchown};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use super::directory_names::{create_free_directory, directory_name, free_name};
use super::document::{Profile, ProfilesDocument};
use super::memory::MemoryOwner;
use super::state::ManagerState;

/// The name of the profiles directory in the configuration directory.
pub const SSH_DIRECTORY_NAME: &str = "ssh";
/// The file of the options, defaults, groups and shared credentials in the profiles
/// directory.
pub const MANAGER_FILE_NAME: &str = "manager.toml";
/// The directory of the profiles' directories in the profiles directory.
pub const PROFILES_DIRECTORY_NAME: &str = "profiles";
/// The directory of the memories of `~/.ssh/config` hosts in the profiles directory.
pub const OPENSSH_DIRECTORY_NAME: &str = "openssh";
/// A profile's own file in its directory.
pub const PROFILE_FILE_NAME: &str = "profile.toml";
/// A host's memory file in its directory.
pub const MEMORY_FILE_NAME: &str = "memory.md";
/// The name of the state file in the state directory.
pub const STATE_FILE_NAME: &str = "ssh-profiles-state.toml";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a valid profiles file: {source}")]
    Parse {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("could not write {path}: {source}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not serialize {path}: {source}")]
    Serialize {
        path: PathBuf,
        source: Box<toml::ser::Error>,
    },
    #[error("the profiles are not written while {0}")]
    ReadOnly(String),
}

impl StoreError {
    /// What happened, for the log: without the file's name, which can be a profile's, and
    /// without the line that could not be read, which can hold a host or a password.
    pub fn for_log(&self) -> String {
        match self {
            Self::Read { source, .. } => format!("a file could not be read: {source}"),
            Self::Parse { .. } => "a file does not hold what it should".to_owned(),
            Self::Write { source, .. } => format!("a file could not be written: {source}"),
            Self::Serialize { .. } => "a file could not be put together".to_owned(),
            Self::ReadOnly(_) => "nothing is written while the profiles can't be read".to_owned(),
        }
    }
}

fn read_text(path: &Path) -> Result<Option<String>, StoreError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StoreError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn parse<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T, StoreError> {
    toml::from_str(text).map_err(|source| StoreError::Parse {
        path: path.to_path_buf(),
        source: Box::new(source),
    })
}

fn serialize<T: Serialize>(path: &Path, value: &T) -> Result<String, StoreError> {
    toml::to_string(value).map_err(|source| StoreError::Serialize {
        path: path.to_path_buf(),
        source: Box::new(source),
    })
}

/// Writes `text` to the file at `path` whole: to a temporary file beside it, moved into
/// place, so that a reader never sees half of it. Where a link is at `path`, the link stays and
/// the file it leads to gets the text.
pub(super) fn write_text(path: &Path, text: &str) -> Result<(), StoreError> {
    let write = |source| StoreError::Write {
        path: path.to_path_buf(),
        source,
    };
    if path.is_symlink() {
        return linked_file(path)
            .and_then(|target| write_linked(&target, text))
            .map_err(write);
    }
    let directory = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(directory).map_err(write)?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(write)?;
    file.write_all(text.as_bytes()).map_err(write)?;
    file.persist(path).map_err(|error| write(error.error))?;
    Ok(())
}

/// The file the link at `path` leads to, through other links, also where there is none yet.
fn linked_file(path: &Path) -> std::io::Result<PathBuf> {
    match std::fs::canonicalize(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        result => return result,
    }
    // Links in a circle are another error, so this ends.
    let mut path = path.to_path_buf();
    while let Ok(link) = std::fs::read_link(&path) {
        path = path.parent().unwrap_or(Path::new("/")).join(link);
    }
    Ok(path)
}

/// Writes `text` to `target`, a file of the user's outside the profiles directory: it keeps its
/// owner and permissions, and is written over where another can't be moved into its place.
fn write_linked(target: &Path, text: &str) -> std::io::Result<()> {
    let directory = target.parent().unwrap_or(Path::new("/"));
    let existing = match std::fs::metadata(target) {
        // One that is not to be written is not replaced either.
        Ok(existing) => {
            std::fs::OpenOptions::new().write(true).open(target)?;
            Some(existing)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(directory)?;
            None
        }
        Err(error) => return Err(error),
    };
    let mut file = match tempfile::NamedTempFile::new_in(directory) {
        Ok(file) => file,
        Err(_) if existing.is_some() => return std::fs::write(target, text),
        Err(error) => return Err(error),
    };
    file.write_all(text.as_bytes())?;
    if let Some(existing) = existing {
        if fchown(file.as_file(), Some(existing.uid()), Some(existing.gid())).is_err() {
            return std::fs::write(target, text);
        }
        file.as_file().set_permissions(existing.permissions())?;
    }
    match file.persist(target) {
        Ok(_) => Ok(()),
        // A file that is a mount point can't be replaced.
        Err(_) => std::fs::write(target, text),
    }
}

/// Reads the file at `path`. A file that does not exist reads as the default value.
pub(super) fn load_file<T: DeserializeOwned + Default>(path: &Path) -> Result<T, StoreError> {
    match read_text(path)? {
        Some(text) => parse(path, &text),
        None => Ok(T::default()),
    }
}

pub(super) fn save_file<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    write_text(path, &serialize(path, value)?)
}

/// The name of the memory directory of the `~/.ssh/config` host `alias`: the alias, with
/// every byte a file name may not safely hold written as `%XX`, so that two aliases never
/// share a directory.
pub fn openssh_directory_name(alias: &str) -> String {
    let mut name = String::new();
    for byte in alias.bytes() {
        let plain = byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
        // A dot is kept inside a name, not at its start, where it would hide the directory
        // or name `.` or `..`.
        if plain || (byte == b'.' && !name.is_empty()) {
            name.push(byte as char);
        } else {
            name.push_str(&format!("%{byte:02X}"));
        }
    }
    if name.is_empty() {
        name.push_str("%00");
    }
    name
}

/// The alias `openssh_directory_name` made `name` from; `None` for a name it never makes.
pub fn openssh_alias_of_directory(name: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = name.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    let alias = String::from_utf8(bytes).ok()?;
    (openssh_directory_name(&alias) == name && alias != "\0").then_some(alias)
}

/// Whether the directory `directory` is one `desired` would have been given: the name
/// itself, or the name with the number that told it from another profile's.
fn follows(directory: &str, desired: &str) -> bool {
    let directory = directory.to_lowercase();
    let desired = desired.to_lowercase();
    match directory.strip_prefix(&desired) {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix('-')
            .is_some_and(|number| number.parse::<u32>().is_ok_and(|number| number >= 2)),
        None => false,
    }
}

/// A profile's directory that could not be read as a profile, and why. The profile is left
/// out, and its directory is left as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadableProfile {
    /// The directory's name under `profiles/`.
    pub directory: String,
    pub reason: String,
}

/// What the store last read or wrote of one profile.
#[derive(Clone, Debug)]
struct StoredProfile {
    directory: String,
    text: String,
}

/// The profiles directory, and what was last read from or written to each of its files,
/// so that a save writes only the files that changed.
#[derive(Debug)]
pub struct ProfileStore {
    root: PathBuf,
    /// The text of `manager.toml`; `None` when there is no such file yet.
    manager: Option<String>,
    /// By the profile's id.
    profiles: BTreeMap<String, StoredProfile>,
    unreadable: Vec<UnreadableProfile>,
    /// Why nothing may be written: `manager.toml` could not be read, and writing would
    /// replace what the user can still repair.
    read_only: Option<String>,
}

impl ProfileStore {
    /// The store on the profiles directory `root`, and the profiles in it. When
    /// `manager.toml` cannot be read, that is the error, and the store is read-only
    /// ([`Self::read_only`]).
    pub fn open(root: &Path) -> (Self, Result<ProfilesDocument, StoreError>) {
        let mut store = Self {
            root: root.to_path_buf(),
            manager: None,
            profiles: BTreeMap::new(),
            unreadable: Vec::new(),
            read_only: None,
        };
        let document = store.load();
        (store, document)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Why nothing is written, when nothing is.
    pub fn read_only(&self) -> Option<&str> {
        self.read_only.as_deref()
    }

    /// The profiles' directories that could not be read as profiles.
    pub fn unreadable(&self) -> &[UnreadableProfile] {
        &self.unreadable
    }

    /// The directory of the stored profile `id`.
    pub fn profile_directory(&self, id: &str) -> Option<PathBuf> {
        let stored = self.profiles.get(id)?;
        Some(self.profiles_directory().join(&stored.directory))
    }

    /// The memory file of `owner`, whether or not it exists yet; `None` for a profile that
    /// is not stored.
    pub fn memory_path_of(&self, owner: &MemoryOwner) -> Option<PathBuf> {
        match owner {
            MemoryOwner::Profile(id) => self.memory_path(id),
            MemoryOwner::OpenSsh(alias) => Some(self.openssh_memory_path(alias)),
        }
    }

    /// Everyone who has a memory directory: the stored profiles, and the `~/.ssh/config`
    /// hosts that were given one.
    pub fn memory_owners(&self) -> Vec<MemoryOwner> {
        let mut owners: Vec<MemoryOwner> = self
            .profiles
            .keys()
            .cloned()
            .map(MemoryOwner::Profile)
            .collect();
        owners.extend(self.openssh_aliases().into_iter().map(MemoryOwner::OpenSsh));
        owners
    }

    /// The memory file of the stored profile `id`, whether or not it exists yet.
    pub fn memory_path(&self, id: &str) -> Option<PathBuf> {
        Some(self.profile_directory(id)?.join(MEMORY_FILE_NAME))
    }

    /// The memory file of the `~/.ssh/config` host `alias`, whether or not it exists yet.
    pub fn openssh_memory_path(&self, alias: &str) -> PathBuf {
        self.root
            .join(OPENSSH_DIRECTORY_NAME)
            .join(openssh_directory_name(alias))
            .join(MEMORY_FILE_NAME)
    }

    /// The aliases of the `~/.ssh/config` hosts that have a memory directory.
    pub fn openssh_aliases(&self) -> Vec<String> {
        let mut aliases: Vec<String> = std::fs::read_dir(self.root.join(OPENSSH_DIRECTORY_NAME))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| openssh_alias_of_directory(&entry.file_name().to_string_lossy()))
            .collect();
        aliases.sort();
        aliases
    }

    fn profiles_directory(&self) -> PathBuf {
        self.root.join(PROFILES_DIRECTORY_NAME)
    }

    fn manager_path(&self) -> PathBuf {
        self.root.join(MANAGER_FILE_NAME)
    }

    /// The names of the directories under `profiles/`, in order.
    fn directory_names(&self) -> Result<Vec<String>, StoreError> {
        let directory = self.profiles_directory();
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(StoreError::Read {
                    path: directory,
                    source,
                });
            }
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        Ok(names)
    }

    /// Reads the directory again. An unreadable `manager.toml` is an error and makes the
    /// store read-only; an unreadable profile is only left out ([`Self::unreadable`]).
    pub fn load(&mut self) -> Result<ProfilesDocument, StoreError> {
        // The profiles are read whatever becomes of `manager.toml`, so that the store knows
        // their directories when a download replaces a file that cannot be read.
        let names = self.directory_names();
        self.profiles.clear();
        self.unreadable.clear();
        let profiles = self.read_profiles(names.as_deref().unwrap_or_default());
        let manager_path = self.manager_path();
        let manager = names
            .and_then(|_| read_text(&manager_path))
            .and_then(|text| {
                let document = match &text {
                    Some(text) => parse::<ProfilesDocument>(&manager_path, text)?,
                    None => ProfilesDocument::default(),
                };
                Ok((text, document))
            });
        match manager {
            Ok((text, mut document)) => {
                self.manager = text;
                self.read_only = None;
                // The profiles are in their own files, wherever else one is written.
                document.profiles = profiles;
                Ok(document)
            }
            Err(error) => {
                self.manager = None;
                self.read_only = Some(error.to_string());
                Err(error)
            }
        }
    }

    fn read_profiles(&mut self, names: &[String]) -> Vec<Profile> {
        let mut profiles = Vec::new();
        for name in names {
            let path = self.profiles_directory().join(name).join(PROFILE_FILE_NAME);
            let read = read_text(&path).and_then(|text| match text {
                Some(text) => Ok(Some((parse::<Profile>(&path, &text)?, text))),
                None => Ok(None),
            });
            let (mut profile, mut text) = match read {
                Ok(Some(read)) => read,
                // A directory without a profile's file is not a profile's.
                Ok(None) => continue,
                Err(error) => {
                    log::error!("ssh profiles: a profile is left out: {}", error.for_log());
                    self.unreadable.push(UnreadableProfile {
                        directory: name.clone(),
                        reason: error.to_string(),
                    });
                    continue;
                }
            };
            if profile.id.is_empty() {
                // A profile made by hand: it gets its id now, and keeps it.
                profile.id = Uuid::new_v4().to_string();
                match serialize(&path, &profile).and_then(|new| {
                    write_text(&path, &new)?;
                    Ok(new)
                }) {
                    Ok(new) => text = new,
                    Err(error) => log::warn!("ssh profiles: {}", error.for_log()),
                }
            }
            if let Some(first) = self.profiles.get(&profile.id) {
                self.unreadable.push(UnreadableProfile {
                    directory: name.clone(),
                    reason: format!(
                        "{} has the id of the profile in {}",
                        path.display(),
                        first.directory
                    ),
                });
                continue;
            }
            self.profiles.insert(
                profile.id.clone(),
                StoredProfile {
                    directory: name.clone(),
                    text,
                },
            );
            profiles.push(profile);
        }
        profiles
    }

    /// Writes what of `document` differs from the files: `manager.toml`, the file of each
    /// profile that changed, the directory of each profile that was renamed. The files of
    /// a profile no longer in `document` are removed.
    pub fn save(&mut self, document: &ProfilesDocument) -> Result<(), StoreError> {
        if let Some(reason) = &self.read_only {
            return Err(StoreError::ReadOnly(reason.clone()));
        }
        let manager_path = self.manager_path();
        let manager = serialize(
            &manager_path,
            &ProfilesDocument {
                profiles: Vec::new(),
                ..document.clone()
            },
        )?;
        if self.manager.as_deref() != Some(manager.as_str()) {
            write_text(&manager_path, &manager)?;
            self.manager = Some(manager);
        }

        let directory = self.profiles_directory();
        let mut taken: BTreeSet<String> = self
            .directory_names()?
            .into_iter()
            .map(|name| name.to_lowercase())
            .collect();
        let mut kept = BTreeSet::new();
        for profile in &document.profiles {
            if profile.id.is_empty() || !kept.insert(profile.id.clone()) {
                continue;
            }
            let desired = directory_name(&profile.name);
            match self.profiles.get(&profile.id).cloned() {
                Some(stored) => {
                    let path = directory.join(&stored.directory).join(PROFILE_FILE_NAME);
                    let text = serialize(&path, profile)?;
                    if text != stored.text {
                        write_text(&path, &text)?;
                    }
                    let mut name = stored.directory.clone();
                    if !follows(&name, &desired) {
                        let free = free_name(&desired, &taken);
                        let (from, to) = (directory.join(&name), directory.join(&free));
                        if std::fs::symlink_metadata(&to).is_err() {
                            match std::fs::rename(&from, &to) {
                                Ok(()) => {
                                    taken.remove(&name.to_lowercase());
                                    taken.insert(free.to_lowercase());
                                    name = free;
                                }
                                // The profile is written; its directory keeps its name
                                // until the next save.
                                Err(error) => log::warn!(
                                    "ssh profiles: could not rename a profile's directory: \
                                     {error}"
                                ),
                            }
                        }
                    }
                    self.profiles.insert(
                        profile.id.clone(),
                        StoredProfile {
                            directory: name,
                            text,
                        },
                    );
                }
                None => {
                    let name = create_free_directory(&directory, &desired, &mut taken).map_err(
                        |source| StoreError::Write {
                            path: directory.clone(),
                            source,
                        },
                    )?;
                    let path = directory.join(&name).join(PROFILE_FILE_NAME);
                    let text = serialize(&path, profile)?;
                    write_text(&path, &text)?;
                    self.profiles.insert(
                        profile.id.clone(),
                        StoredProfile {
                            directory: name,
                            text,
                        },
                    );
                }
            }
        }

        let removed: Vec<String> = self
            .profiles
            .keys()
            .filter(|id| !kept.contains(*id))
            .cloned()
            .collect();
        for id in removed {
            let Some(stored) = self.profiles.remove(&id) else {
                continue;
            };
            let gone = directory.join(&stored.directory);
            for file in [PROFILE_FILE_NAME, MEMORY_FILE_NAME] {
                let path = gone.join(file);
                if let Err(source) = std::fs::remove_file(&path)
                    && source.kind() != std::io::ErrorKind::NotFound
                {
                    return Err(StoreError::Write { path, source });
                }
            }
            // What else the user keeps there stays, in a directory that is no profile's.
            let _ = std::fs::remove_dir(&gone);
        }
        Ok(())
    }
}

/// The profiles in the profiles directory `root`.
pub fn load_profiles(root: &Path) -> Result<ProfilesDocument, StoreError> {
    ProfileStore::open(root).1
}

/// Makes the profiles directory `root` hold `document`, in place of what it holds: a
/// download's write. A `manager.toml` that cannot be read does not stand in its way; a
/// profile's directory that cannot be read is left as it is.
pub fn save_profiles(root: &Path, document: &ProfilesDocument) -> Result<(), StoreError> {
    let (mut store, _) = ProfileStore::open(root);
    store.read_only = None;
    store.save(document)
}

pub fn load_state(path: &Path) -> Result<ManagerState, StoreError> {
    load_file(path)
}

pub fn save_state(path: &Path, state: &ManagerState) -> Result<(), StoreError> {
    save_file(path, state)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
