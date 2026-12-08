// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::time::Duration;

use instant::Instant;

use super::*;

#[test]
fn the_command_runs_only_after_the_process_has_ended() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("started");
    let mut waited_for = command::blocking::Command::new("sleep")
        .arg("1")
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();

    start_after_exit(
        waited_for.id(),
        &["touch".into(), marker.clone().into_os_string()],
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(!marker.exists(), "started while the process still ran");

    waited_for.wait().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !marker.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(marker.exists(), "not started after the process ended");
}
