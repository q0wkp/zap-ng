// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::fs;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

use super::*;

/// A directory as a ZapNG process that ended without quitting leaves it: the socket and the
/// lock file are there, and nothing listens or holds the lock.
fn leftover(parent: &Path, name: &str, with_lock: bool) -> PathBuf {
    let directory = parent.join(format!("{DIRECTORY_PREFIX}{name}"));
    fs::create_dir(&directory).unwrap();
    drop(UnixListener::bind(directory.join(SOCKET_NAME)).unwrap());
    if with_lock {
        fs::write(directory.join(LOCK_NAME), b"").unwrap();
    }
    directory
}

#[test]
fn a_directory_left_by_a_dead_process_is_removed() {
    let parent = tempfile::tempdir().unwrap();
    let with_lock = leftover(parent.path(), "crashed", true);
    // What a ZapNG from before the lock existed leaves.
    let without_lock = leftover(parent.path(), "older", false);

    remove_stale_in(parent.path());

    assert!(!with_lock.exists());
    assert!(!without_lock.exists());
}

#[test]
fn the_directory_of_a_running_process_is_kept() {
    let parent = tempfile::tempdir().unwrap();
    let (directory, _listener) = SocketDirectory::create_in(parent.path()).unwrap();
    let socket = directory.socket();

    remove_stale_in(parent.path());

    assert!(socket.exists());
    assert!(socket.parent().unwrap().join(LOCK_NAME).exists());
}

#[test]
fn a_locked_directory_is_kept_even_when_nothing_listens() {
    let parent = tempfile::tempdir().unwrap();
    let (directory, listener) = SocketDirectory::create_in(parent.path()).unwrap();
    let socket = directory.socket();
    drop(listener);

    remove_stale_in(parent.path());

    assert!(socket.exists());
}

#[test]
fn a_directory_without_a_lock_whose_socket_answers_is_kept() {
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join(format!("{DIRECTORY_PREFIX}older"));
    fs::create_dir(&directory).unwrap();
    let _listener = UnixListener::bind(directory.join(SOCKET_NAME)).unwrap();

    remove_stale_in(parent.path());

    assert!(directory.join(SOCKET_NAME).exists());
}

#[test]
fn a_directory_is_removed_once_its_owner_is_gone() {
    let parent = tempfile::tempdir().unwrap();
    let (directory, listener) = SocketDirectory::create_in(parent.path()).unwrap();
    let path = directory.socket().parent().unwrap().to_path_buf();
    // A process that ends without quitting removes nothing; its lock and its socket end
    // with it.
    let SocketDirectory {
        directory,
        _lock: lock,
    } = directory;
    let _ = directory.keep();
    drop(lock);
    drop(listener);
    assert!(path.exists());

    remove_stale_in(parent.path());

    assert!(!path.exists());
}

#[test]
fn removing_the_directory_leaves_nothing() {
    let parent = tempfile::tempdir().unwrap();
    let (directory, _listener) = SocketDirectory::create_in(parent.path()).unwrap();

    directory.remove().unwrap();

    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
}

#[test]
fn dropping_the_directory_leaves_nothing() {
    let parent = tempfile::tempdir().unwrap();
    let (directory, _listener) = SocketDirectory::create_in(parent.path()).unwrap();

    drop(directory);

    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
}

#[test]
fn what_is_not_an_askpass_directory_is_left_alone() {
    let parent = tempfile::tempdir().unwrap();
    let other = parent.path().join("zap-ng-zmx-1");
    fs::create_dir(&other).unwrap();
    fs::write(other.join(LOCK_NAME), b"").unwrap();
    let file = parent.path().join(format!("{DIRECTORY_PREFIX}file"));
    fs::write(&file, b"").unwrap();
    let target = parent.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("kept"), b"").unwrap();
    let link = parent.path().join(format!("{DIRECTORY_PREFIX}link"));
    std::os::unix::fs::symlink(&target, &link).unwrap();

    remove_stale_in(parent.path());

    assert!(other.join(LOCK_NAME).exists());
    assert!(file.exists());
    assert!(link.exists());
    assert!(target.join("kept").exists());
    assert!(!target.join(LOCK_NAME).exists());
}
