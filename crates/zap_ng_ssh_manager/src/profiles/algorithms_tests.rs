// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn the_names_are_read_one_a_line() {
    let output = "curve25519-sha256\ncurve25519-sha256@libssh.org\nsntrup761x25519-sha512\n";
    assert_eq!(
        parse_algorithm_list(output),
        vec![
            "curve25519-sha256",
            "curve25519-sha256@libssh.org",
            "sntrup761x25519-sha512"
        ]
    );
}

#[test]
fn blank_lines_carriage_returns_and_repeats_are_dropped() {
    let output = "\r\n  aes256-ctr \r\n\naes256-ctr\naes128-ctr\r\n";
    assert_eq!(
        parse_algorithm_list(output),
        vec!["aes256-ctr", "aes128-ctr"]
    );
}

#[test]
fn a_line_that_is_not_a_name_is_left_out() {
    let output = "unknown option -- Q\nusage: ssh [-46AaCfGgKkMNnqsTtVvXxYy]\nhmac-sha2-256\n";
    assert_eq!(parse_algorithm_list(output), vec!["hmac-sha2-256"]);
}

#[test]
fn no_output_gives_no_names() {
    assert!(parse_algorithm_list("").is_empty());
}
