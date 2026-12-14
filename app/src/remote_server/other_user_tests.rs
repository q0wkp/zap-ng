// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn the_check_is_read_from_its_marker_line() {
    assert_eq!(
        parse_check("noise\nZAPNG_EXT=present\n"),
        Some(Install::Present)
    );
    assert_eq!(parse_check("ZAPNG_EXT=outdated"), Some(Install::Outdated));
    assert_eq!(parse_check(" ZAPNG_EXT=missing \n"), Some(Install::Missing));
    assert_eq!(parse_check("ZAPNG_EXT=installed"), None);
    assert_eq!(parse_check(""), None);
}

#[test]
fn only_a_finished_install_counts() {
    assert!(installed("ZAPNG_EXT=installed\n"));
    assert!(!installed("ZAPNG_EXT=corrupt\n"));
    assert!(!installed("cp: No such file or directory\n"));
}

#[test]
fn paths_of_the_install_are_taken_from_the_users_own_home() {
    for script in [
        check_script(),
        install_script("/tmp/zap-ng-stage-x", "1 2"),
        proxy_command("key", "/tmp/zap-ng-relay-x/s"),
    ] {
        assert!(script.starts_with("sh -c "), "{script}");
        assert!(script.contains("id -un"), "{script}");
        assert!(!script.contains("~/"), "{script}");
    }
}
