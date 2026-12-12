// Modified by q0wkp in 2026: added tests for PasswordPromptWatch.

use super::{PasswordPromptWatch, bytes_look_like_password_prompt};

fn matches(input: &str) -> bool {
    bytes_look_like_password_prompt(input.as_bytes())
}

#[test]
fn matches_typical_password_prompt() {
    assert!(matches("user@host's password: "));
    assert!(matches("Password:"));
    assert!(matches("password: \r\n"));
}

#[test]
fn matches_sudo_password_prompt() {
    assert!(matches("[sudo] password for alice: "));
}

#[test]
fn matches_passphrase_prompt() {
    assert!(matches("Enter passphrase for key '/home/u/.ssh/id_rsa': "));
}

#[test]
fn does_not_match_motd_with_password_word() {
    assert!(!matches("Welcome! Please change your password soon.\n# "));
    assert!(!matches(
        "Last login: Mon Jan 1 password rotated yesterday\n"
    ));
}

#[test]
fn does_not_match_no_colon() {
    assert!(!matches("password\n"));
    assert!(!matches("Enter password please\n"));
}

#[test]
fn watch_reports_a_prompt_once() {
    let mut watch = PasswordPromptWatch::default();
    assert!(!watch.take_prompt());
    watch.push(b"alice@host's pass");
    assert!(!watch.take_prompt());
    watch.push(b"word: ");
    assert!(watch.take_prompt());
    assert!(!watch.take_prompt());
    watch.push(b"\r\nPermission denied, please try again.\r\n");
    assert!(!watch.take_prompt());
    watch.push(b"alice@host's password: ");
    assert!(watch.take_prompt());
}

#[test]
fn watch_keeps_the_latest_output_only() {
    for read_size in [1, 1_000, 10_000, 100_000] {
        let mut watch = PasswordPromptWatch::default();
        watch.push(b"Password: ");
        for output in [b'y'; 100_000].chunks(read_size) {
            watch.push(output);
            assert!(watch.latest.len() <= 2 * PasswordPromptWatch::WINDOW);
        }
        assert!(watch.latest.len() >= PasswordPromptWatch::WINDOW);
        assert!(!watch.take_prompt());
        watch.push(b"\nPassword: ");
        assert!(watch.take_prompt());
    }
}
