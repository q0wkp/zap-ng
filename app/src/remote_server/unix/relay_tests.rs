// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use super::*;

fn own_uid() -> libc::uid_t {
    // SAFETY: geteuid(2) always succeeds.
    unsafe { libc::geteuid() }
}

#[test]
fn the_kernel_names_the_user_at_the_other_end() {
    let (here, _there) = UnixStream::pair().unwrap();
    assert_eq!(peer_uid_of(&here), Some(own_uid()));
}

#[test]
fn a_user_name_resolves_to_its_uid() {
    assert_eq!(uid_of_user("root"), Some(0));
    assert_eq!(uid_of_user("zap-ng-no-such-user"), None);
}

#[test]
fn bytes_cross_between_two_sockets_and_both_close_together() {
    let (relay_far, relay_near) = UnixStream::pair().unwrap();
    let (daemon_near, mut daemon_far) = UnixStream::pair().unwrap();
    let bridge = std::thread::spawn(move || bridge_streams(relay_near, daemon_near));

    let mut relay_far = relay_far;
    relay_far.write_all(b"to the daemon").unwrap();
    let mut received = [0u8; 13];
    daemon_far.read_exact(&mut received).unwrap();
    assert_eq!(&received, b"to the daemon");

    daemon_far.write_all(b"to the relay").unwrap();
    let mut received = [0u8; 12];
    relay_far.read_exact(&mut received).unwrap();
    assert_eq!(&received, b"to the relay");

    // One end closing ends the other: the far relay end reads the end of the stream.
    drop(daemon_far);
    let mut rest = vec![];
    relay_far.read_to_end(&mut rest).unwrap();
    assert!(rest.is_empty());
    bridge.join().unwrap().unwrap();
}

#[test]
fn the_relay_refuses_a_directory_that_exists() {
    let directory = std::env::temp_dir().join(format!("zap-ng-relay-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let result = run(&directory.join("s"), "root", None);
    std::fs::remove_dir_all(&directory).unwrap();
    assert!(result.is_err());
}

/// An install in a new directory: a binary and the resources beside it.
fn install() -> (tempfile::TempDir, PathBuf) {
    use std::os::unix::fs::PermissionsExt as _;
    let install = tempfile::tempdir().unwrap();
    let binary = install.path().join("zap-ng");
    std::fs::write(&binary, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&binary, Permissions::from_mode(0o700)).unwrap();
    let skills = install
        .path()
        .join(BUNDLED_RESOURCES_DIR_NAME)
        .join("skills");
    std::fs::create_dir_all(&skills).unwrap();
    std::fs::write(skills.join("one"), "a skill").unwrap();
    (install, binary)
}

#[test]
fn the_copy_holds_the_install_for_others_to_run_and_goes_with_the_relay() {
    use std::os::unix::fs::PermissionsExt as _;
    let (_install, binary) = install();
    let parent = tempfile::tempdir().unwrap();

    // The install's binary may be a link to the file.
    let link = binary.with_file_name("link");
    std::os::unix::fs::symlink(&binary, &link).unwrap();
    let copy = InstallCopy::make(&[parent.path()], "copy", &link).unwrap();
    let directory = parent.path().join("copy");
    let server = directory.join(RELAY_COPY_BINARY);
    assert!(!std::fs::symlink_metadata(&server).unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(&server).unwrap(), "#!/bin/sh\n");
    assert_eq!(
        std::fs::read_to_string(
            directory
                .join(BUNDLED_RESOURCES_DIR_NAME)
                .join("skills")
                .join("one")
        )
        .unwrap(),
        "a skill"
    );
    for path in [&directory, &server] {
        let mode = std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755, "{}", path.display());
    }
    // Only the finished copy is left to be found.
    assert!(!directory.join(".unfinished").exists());

    drop(copy);
    assert!(!directory.exists());
    assert!(binary.exists());
}

#[test]
fn the_copy_passes_over_a_place_it_cannot_use() {
    let (_install, binary) = install();
    let parent = tempfile::tempdir().unwrap();
    let missing = parent.path().join("missing");
    let taken = tempfile::tempdir().unwrap();
    std::fs::create_dir(taken.path().join("copy")).unwrap();

    let copy = InstallCopy::make(&[&missing, taken.path(), parent.path()], "copy", &binary);
    assert!(copy.is_ok());
    assert!(parent.path().join("copy").join(RELAY_COPY_BINARY).exists());
    // A directory that was there before is not the relay's, and is left alone.
    assert!(taken.path().join("copy").exists());

    assert!(InstallCopy::make(&[&missing], "copy", &binary).is_err());
    assert!(InstallCopy::make(&[parent.path()], "../copy", &binary).is_err());
}
