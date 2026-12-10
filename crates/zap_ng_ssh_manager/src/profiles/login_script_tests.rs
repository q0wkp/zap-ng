// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn script(expect: &str, send: &str) -> LoginScript {
    LoginScript {
        expect: expect.into(),
        send: send.into(),
        ..Default::default()
    }
}

#[test]
fn escapes_are_read() {
    assert_eq!(unescape(r"a\tb\n"), "a\tb\n");
    assert_eq!(unescape(r"\e[0m\x41é"), "\x1b[0mA\u{e9}");
    assert_eq!(unescape(r"\$ \\ \q"), "$ \\ q");
    assert_eq!(unescape(r"\xZZ end\"), "xZZ end\\");
}

#[test]
fn steps_that_expect_nothing_are_typed_at_once_up_to_the_first_that_waits() {
    let scripts = [
        script("", "cd /srv"),
        script("", "ls"),
        script("$ ", "uptime"),
        script("", "late"),
    ];
    let (mut scripts, immediate) = LoginScripts::start(&scripts);
    assert_eq!(immediate, ["cd /srv\n", "ls\n"]);
    assert!(!scripts.is_done());
    // A step that expects nothing but stands after one that waits matches any output.
    assert_eq!(scripts.feed("user@host:~$ "), ["uptime\n", "late\n"]);
    assert!(scripts.is_done());
}

#[test]
fn a_required_step_holds_back_those_after_it() {
    let (mut scripts, _) =
        LoginScripts::start(&[script("login:", "me"), script("Password:", "pw")]);
    assert!(scripts.feed("Password:").is_empty());
    assert_eq!(scripts.feed("login:"), ["me\n"]);
    assert_eq!(scripts.feed("Password:"), ["pw\n"]);
}

#[test]
fn an_optional_step_that_does_not_match_is_dropped() {
    let mut optional = script("motd", "q");
    optional.optional = true;
    let (mut scripts, _) = LoginScripts::start(&[optional, script("$ ", "ls")]);
    assert_eq!(scripts.feed("host:~$ "), ["ls\n"]);
    assert!(scripts.feed("motd").is_empty());
}

#[test]
fn a_pattern_step_matches_as_a_regular_expression() {
    let mut pattern = script(r"code \d{3}:", "ok");
    pattern.is_regex = true;
    let (mut scripts, _) = LoginScripts::start(&[pattern]);
    assert!(scripts.feed("code ab:").is_empty());
    assert_eq!(scripts.feed("enter code 123:"), ["ok\n"]);
}

#[test]
fn a_pattern_that_is_not_valid_is_left_out() {
    let mut broken = script("(", "never");
    broken.is_regex = true;
    let (mut scripts, _) = LoginScripts::start(&[broken, script("$ ", "ls")]);
    assert_eq!(scripts.feed("$ "), ["ls\n"]);
}
