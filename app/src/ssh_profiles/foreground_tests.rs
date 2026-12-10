// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::ffi::OsString;

use super::*;

fn command(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

#[test]
fn takes_the_arguments_of_ssh_by_any_path() {
    assert_eq!(
        ssh_args(&command(&["/usr/bin/ssh", "-p", "22", "web-1"])),
        Some(vec![
            "-p".to_string(),
            "22".to_string(),
            "web-1".to_string()
        ])
    );
    assert_eq!(ssh_args(&command(&["ssh"])), Some(Vec::new()));
}

#[test]
fn leaves_other_programs_alone() {
    assert_eq!(ssh_args(&command(&["sshd", "-D"])), None);
    assert_eq!(ssh_args(&command(&["/usr/bin/ssh-agent"])), None);
    assert_eq!(ssh_args(&command(&[])), None);
}

#[test]
fn reads_the_process_group_after_a_command_name_with_spaces() {
    assert_eq!(
        process_group_of_stat("4242 (my (odd) prog) S 4000 4242 4000 34816"),
        Some(4242)
    );
    assert_eq!(process_group_of_stat("garbage"), None);
}
