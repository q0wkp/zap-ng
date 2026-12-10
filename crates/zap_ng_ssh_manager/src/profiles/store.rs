// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Reading and writing the profiles file and the state file, both TOML.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::document::ProfilesDocument;
use super::state::ManagerState;

/// The name of the profiles file in the configuration directory.
pub const PROFILES_FILE_NAME: &str = "ssh-profiles.toml";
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
}

/// Reads the file at `path`. A file that does not exist reads as the default value.
pub(super) fn load_file<T: DeserializeOwned + Default>(path: &Path) -> Result<T, StoreError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(source) => {
            return Err(StoreError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    toml::from_str(&text).map_err(|source| StoreError::Parse {
        path: path.to_path_buf(),
        source: Box::new(source),
    })
}

/// Writes the file at `path` whole: to a temporary file beside it, moved into place, so that
/// a reader never sees half of it.
pub(super) fn save_file<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    let text = toml::to_string(value).map_err(|source| StoreError::Serialize {
        path: path.to_path_buf(),
        source: Box::new(source),
    })?;
    let write = |source| StoreError::Write {
        path: path.to_path_buf(),
        source,
    };
    let directory = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(directory).map_err(write)?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(write)?;
    file.write_all(text.as_bytes()).map_err(write)?;
    file.persist(path).map_err(|error| write(error.error))?;
    Ok(())
}

pub fn load_profiles(path: &Path) -> Result<ProfilesDocument, StoreError> {
    load_file(path)
}

pub fn save_profiles(path: &Path, document: &ProfilesDocument) -> Result<(), StoreError> {
    save_file(path, document)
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
