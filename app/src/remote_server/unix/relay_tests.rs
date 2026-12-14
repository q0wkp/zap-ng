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
    let result = run(&directory.join("s"), "root");
    std::fs::remove_dir_all(&directory).unwrap();
    assert!(result.is_err());
}
