// SPDX-FileCopyrightText: 2026 q0wkp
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

fn changed_in(file: &Path, line: usize) -> ChangedHostKey {
    ChangedHostKey {
        host: "web.lan".into(),
        key_type: "ED25519".into(),
        fingerprint: "SHA256:new".into(),
        known_hosts_file: file.to_string_lossy().into_owned(),
        line,
    }
}

/// Whether a program of that name is in one of the directories of `PATH`.
fn is_installed(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|directory| directory.join(program).is_file()))
        .unwrap_or(false)
}

#[test]
fn a_key_type_is_named_as_ssh_names_it() {
    assert_eq!(key_type_name("ssh-ed25519"), "ED25519");
    assert_eq!(key_type_name("ecdsa-sha2-nistp256"), "ECDSA");
    assert_eq!(key_type_name("ssh-rsa"), "RSA");
    assert_eq!(key_type_name("rsa-sha2-512"), "RSA");
    assert_eq!(key_type_name("ssh-dss"), "DSA");
    // The name of OpenSSH 10.4 and 10.5, and that of 10.6.
    assert_eq!(
        key_type_name("ssh-mldsa44-ed25519@openssh.com"),
        "MLDSA44-ED25519"
    );
    assert_eq!(key_type_name("ssh-mldsa44-ed25519"), "MLDSA44-ED25519");
    assert_eq!(key_type_name("sk-ssh-ed25519@openssh.com"), "ED25519-SK");
    assert_eq!(
        key_type_name("sk-ecdsa-sha2-nistp256@openssh.com"),
        "ECDSA-SK"
    );
    assert_eq!(
        key_type_name("ssh-xmss@openssh.com"),
        "SSH-XMSS@OPENSSH.COM"
    );
}

#[test]
fn the_known_key_is_read_from_the_line_ssh_names() {
    let contents = format!(
        "# hosts\nother.lan ssh-ed25519 {OTHER_KEY}\n|1|c2FsdA==|aGFzaA== ssh-ed25519 {KEY} note\n"
    );
    assert_eq!(
        known_key_on_line(&contents, 3),
        Some(KnownKey {
            key_type: "ED25519".into(),
            fingerprint: FINGERPRINT.into(),
        })
    );
    // A comment, a line past the end and line 0 hold no key.
    assert_eq!(known_key_on_line(&contents, 1), None);
    assert_eq!(known_key_on_line(&contents, 4), None);
    assert_eq!(known_key_on_line(&contents, 0), None);
}

#[test]
fn a_line_is_removed_only_while_it_holds_the_known_key() {
    let contents = format!(
        "other.lan ssh-ed25519 {OTHER_KEY}\r\nweb.lan ssh-ed25519 {KEY}\nlast.lan ssh-ed25519 {OTHER_KEY}"
    );
    assert_eq!(
        without_key_on_line(&contents, 2, FINGERPRINT),
        Some(format!(
            "other.lan ssh-ed25519 {OTHER_KEY}\r\nlast.lan ssh-ed25519 {OTHER_KEY}"
        ))
    );
    // The file changed since ssh read it: the line now holds another key.
    assert_eq!(without_key_on_line(&contents, 1, FINGERPRINT), None);
    assert_eq!(without_key_on_line(&contents, 9, FINGERPRINT), None);
    assert_eq!(without_key_on_line(&contents, 0, FINGERPRINT), None);
}

#[test]
fn ssh_keygen_is_told_the_host_and_the_file() {
    let changed = changed_in(Path::new("/home/me/.ssh/known_hosts"), 12);
    assert_eq!(
        forget_host_args(&changed),
        ["-R", "web.lan", "-f", "/home/me/.ssh/known_hosts"]
    );
}

#[test]
fn forgetting_a_changed_key_removes_the_host_and_keeps_the_others() {
    if !is_installed("ssh-keygen") {
        eprintln!("ssh-keygen is not installed: not run");
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("known_hosts");
    std::fs::write(
        &file,
        format!("other.lan ssh-ed25519 {OTHER_KEY}\nweb.lan ssh-ed25519 {KEY}\n"),
    )
    .unwrap();
    let changed = changed_in(&file, 2);
    let known = last_known_key(&changed);
    assert_eq!(
        known.as_ref().map(|key| key.fingerprint.as_str()),
        Some(FINGERPRINT)
    );
    forget_changed_host_key(&changed, known.as_ref()).unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("other.lan ssh-ed25519 {OTHER_KEY}\n")
    );
}

#[test]
fn the_named_line_goes_even_when_the_file_names_the_host_another_way() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("known_hosts");
    // The file knows the host by an alias that `ssh-keygen -R web.lan` does not find.
    std::fs::write(
        &file,
        format!("other.lan ssh-ed25519 {OTHER_KEY}\nalias.lan ssh-ed25519 {KEY}\n"),
    )
    .unwrap();
    let changed = changed_in(&file, 2);
    let known = last_known_key(&changed);
    forget_changed_host_key(&changed, known.as_ref()).unwrap();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("other.lan ssh-ed25519 {OTHER_KEY}\n")
    );
}

#[test]
fn nothing_to_forget_in_a_missing_file_is_an_error_without_ssh_keygen_or_none_with() {
    let directory = tempfile::tempdir().unwrap();
    let changed = changed_in(&directory.path().join("absent"), 1);
    assert_eq!(last_known_key(&changed), None);
    // With no line to remove, the outcome is ssh-keygen's own.
    let _ = forget_changed_host_key(&changed, None);
    assert!(!directory.path().join("absent").exists());
}
