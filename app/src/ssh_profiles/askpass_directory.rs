// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The directory that holds the askpass socket, and its removal.
//!
//! Each running ZapNG has one, `zap-ng-askpass-<random>` in the temporary directory. The
//! process removes it when it quits. One that ends without quitting (a crash, a kill) leaves
//! its directory behind, and the next ZapNG to start removes it.
//!
//! Whether a directory's process is still alive is told by a lock, not by a process id,
//! which the system gives out again: the owner holds an exclusive lock on the file `lock` in
//! the directory for as long as it lives, and the system releases it when the process ends,
//! however it ends. A directory is removed only by whoever holds that lock. A ZapNG from
//! before the lock existed holds none, so a directory whose socket still answers is left
//! alone as well.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

const DIRECTORY_PREFIX: &str = "zap-ng-askpass-";
const SOCKET_NAME: &str = "askpass.sock";
const LOCK_NAME: &str = "lock";

/// How often a directory is made again when another process, taking it for a leftover,
/// removed it before it was locked. Each attempt uses a new name, so one is enough in
/// practice.
const CREATE_ATTEMPTS: usize = 5;

/// The directory of a running ZapNG's askpass socket. It is removed when this is dropped or
/// [`SocketDirectory::remove`] is called; until then no other process removes it.
pub(super) struct SocketDirectory {
    // Declared before the lock, so that the directory is removed while the lock is held.
    directory: tempfile::TempDir,
    _lock: File,
}

impl SocketDirectory {
    /// Makes the directory in the temporary directory and listens on its socket.
    pub(super) fn create() -> io::Result<(Self, UnixListener)> {
        Self::create_in(&std::env::temp_dir())
    }

    pub(super) fn create_in(parent: &Path) -> io::Result<(Self, UnixListener)> {
        let mut last_error = None;
        for _ in 0..CREATE_ATTEMPTS {
            match Self::try_create_in(parent) {
                Ok(created) => return Ok(created),
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or_else(|| io::Error::other("no attempt was made")))
    }

    /// Fails when another process holds the directory's lock or has removed the directory:
    /// it is then removing it as a leftover, and the caller starts over with a new one.
    fn try_create_in(parent: &Path) -> io::Result<(Self, UnixListener)> {
        let directory = tempfile::Builder::new()
            .prefix(DIRECTORY_PREFIX)
            .tempdir_in(parent)?;
        let lock = open_lock(directory.path())?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::Error(error) => error,
            TryLockError::WouldBlock => io::Error::from(io::ErrorKind::WouldBlock),
        })?;
        let listener = UnixListener::bind(directory.path().join(SOCKET_NAME))?;
        Ok((
            Self {
                directory,
                _lock: lock,
            },
            listener,
        ))
    }

    pub(super) fn socket(&self) -> PathBuf {
        self.directory.path().join(SOCKET_NAME)
    }

    /// Removes the directory with what it holds.
    pub(super) fn remove(self) -> io::Result<()> {
        self.directory.close()
    }
}

fn open_lock(directory: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(directory.join(LOCK_NAME))
}

/// Removes the directories that ZapNG processes no longer alive left in the temporary
/// directory.
pub(super) fn remove_stale() {
    remove_stale_in(&std::env::temp_dir());
}

pub(super) fn remove_stale_in(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let user = nix::unistd::getuid().as_raw();
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(DIRECTORY_PREFIX)
        {
            continue;
        }
        let path = entry.path();
        // Not followed: a link with such a name is not a directory of ours.
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !metadata.is_dir() || metadata.uid() != user {
            continue;
        }
        if let Err(error) = remove_if_stale(&path) {
            log::warn!(
                "ssh profiles: could not remove the leftover askpass directory {}: {error}",
                path.display()
            );
        }
    }
}

/// Removes `directory` unless a running ZapNG uses it. A directory that went away meanwhile
/// (another process removed it) is no failure.
fn remove_if_stale(directory: &Path) -> io::Result<()> {
    let lock = match open_lock(directory) {
        Ok(lock) => lock,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    match lock.try_lock() {
        Ok(()) => {}
        // Its owner is alive, or another process is removing it.
        Err(TryLockError::WouldBlock) => return Ok(()),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    if socket_answers(&directory.join(SOCKET_NAME)) {
        return Ok(());
    }
    // The lock file goes last and the directory is removed only when empty: a process that
    // made the directory a moment ago and locks a new lock file after ours is gone keeps
    // its directory.
    for entry in fs::read_dir(directory)?.flatten() {
        if entry.file_name() != LOCK_NAME {
            ignore_missing(fs::remove_file(entry.path()))?;
        }
    }
    ignore_missing(fs::remove_file(directory.join(LOCK_NAME)))?;
    ignore_missing(fs::remove_dir(directory))
}

/// Whether a process listens on `socket`: a ZapNG from before the lock existed is alive
/// then. Only a refused connection or a missing socket says that none does.
fn socket_answers(socket: &Path) -> bool {
    match UnixStream::connect(socket) {
        Ok(_) => true,
        Err(error) => !matches!(
            error.kind(),
            io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
        ),
    }
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
#[path = "askpass_directory_tests.rs"]
mod tests;
