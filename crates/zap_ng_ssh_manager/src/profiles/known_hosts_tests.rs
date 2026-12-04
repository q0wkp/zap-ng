// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::*;

// A real Ed25519 public key and the fingerprint `ssh-keygen -lf` prints for it.
const KEY: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIKSzScrt3vWYcxBPdU/20gmLmMjDn44thLz7djJQQ7X9";
const FINGERPRINT: &str = "SHA256:+h0Z9qdg6vB6JwGdGpzZuo8wIqUTCzUplPb4i/5Co3M";
const OTHER_KEY: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIGhBpFGfY9SnKozIqopWsgvlnXvpfY0T1YBLneTsF54f";

#[test]
fn the_fingerprint_of_a_line_is_the_one_ssh_prints() {
    let plain = format!("github.com ssh-ed25519 {KEY}");
    assert_eq!(key_fingerprint(&plain).as_deref(), Some(FINGERPRINT));
    let hashed = format!("|1|c2FsdA==|aGFzaA== ssh-ed25519 {KEY} a comment");
    assert_eq!(key_fingerprint(&hashed).as_deref(), Some(FINGERPRINT));
    let marked = format!("@cert-authority *.lan ssh-ed25519 {KEY}");
    assert_eq!(key_fingerprint(&marked).as_deref(), Some(FINGERPRINT));
    assert_eq!(key_fingerprint("# github.com ssh-ed25519 AAAA"), None);
    assert_eq!(key_fingerprint(""), None);
    assert_eq!(key_fingerprint("host ssh-ed25519 AAAA*notbase64"), None);
}

#[test]
fn only_the_line_added_for_the_key_is_removed() {
    // The same key is already known under another name: that line stays.
    let before = format!("old.lan ssh-ed25519 {KEY}\nother.lan ssh-ed25519 {OTHER_KEY}\n");
    let now = format!("{before}web.lan ssh-ed25519 {KEY}\n");
    assert_eq!(
        without_added_key(&before, &now, FINGERPRINT).as_deref(),
        Some(before.as_str())
    );
}

#[test]
fn nothing_is_removed_when_ssh_added_nothing_for_the_key() {
    let before = format!("old.lan ssh-ed25519 {KEY}\n");
    assert_eq!(without_added_key(&before, &before, FINGERPRINT), None);
    // A line another ssh added meanwhile, for another key.
    let now = format!("{before}new.lan ssh-ed25519 {OTHER_KEY}\n");
    assert_eq!(without_added_key(&before, &now, FINGERPRINT), None);
}

#[test]
fn lines_added_meanwhile_for_other_keys_are_kept() {
    let before = String::new();
    let now = format!("web.lan ssh-ed25519 {KEY}\nnew.lan ssh-ed25519 {OTHER_KEY}");
    assert_eq!(
        without_added_key(&before, &now, FINGERPRINT),
        Some(format!("new.lan ssh-ed25519 {OTHER_KEY}"))
    );
}

#[test]
fn a_fingerprint_that_cannot_be_compared_takes_every_added_key() {
    let before = format!("old.lan ssh-ed25519 {OTHER_KEY}\n");
    let now = format!("{before}web.lan ssh-ed25519 {KEY}\n# a note\n");
    assert_eq!(
        without_added_key(&before, &now, "MD5:aa:bb"),
        Some(format!("{before}# a note\n"))
    );
}

#[test]
fn the_files_come_from_what_ssh_says() {
    let home = Path::new("/home/me");
    assert_eq!(
        known_hosts_files("hostname web\n", home),
        vec![
            PathBuf::from("/home/me/.ssh/known_hosts"),
            PathBuf::from("/home/me/.ssh/known_hosts2")
        ]
    );
    assert_eq!(
        known_hosts_files(
            "user me\nuserknownhostsfile ~/.ssh/work_hosts /etc/hosts_keys %d/x none\n",
            home
        ),
        vec![
            PathBuf::from("/home/me/.ssh/work_hosts"),
            PathBuf::from("/etc/hosts_keys"),
            PathBuf::from("/home/me/x")
        ]
    );
    assert!(known_hosts_files("userknownhostsfile /dev/%k\n", home).is_empty());
}

#[test]
fn a_key_accepted_once_is_removed_after_ssh_records_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("known_hosts");
    let before = format!("old.lan ssh-ed25519 {OTHER_KEY}\n");
    std::fs::write(&path, &before).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let missing = directory.path().join("known_hosts2");

    let once = OneTimeHostKey::watch(vec![path.clone(), missing.clone()], FINGERPRINT);
    // Nothing to remove until ssh has written.
    assert!(!once.forget());

    // ssh appends some time after it was answered.
    let writer = {
        let path = path.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
            writeln!(file, "web.lan ssh-ed25519 {KEY}").unwrap();
        })
    };
    assert!(once.forget_within(Duration::from_secs(5), Duration::from_millis(10)));
    writer.join().unwrap();

    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(!missing.exists());
}

#[test]
fn waiting_ends_when_ssh_never_records_the_key() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("known_hosts");
    std::fs::write(&path, "").unwrap();
    let once = OneTimeHostKey::watch(vec![path], FINGERPRINT);
    assert!(!once.forget_within(Duration::from_millis(30), Duration::from_millis(10)));
}

#[test]
fn a_linked_known_hosts_file_stays_a_link() {
    let directory = tempfile::tempdir().unwrap();
    let real = directory.path().join("real_hosts");
    let link = directory.path().join("known_hosts");
    std::fs::write(&real, "").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let once = OneTimeHostKey::watch(vec![link.clone()], FINGERPRINT);
    std::fs::write(&real, format!("web.lan ssh-ed25519 {KEY}\n")).unwrap();
    assert!(once.forget());
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "");
}
