// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

/// What goes to the terminal for `bytes` from the keyboard.
fn sent(replacement: Option<&'static [u8]>, bytes: &'static [u8]) -> Vec<u8> {
    backspace_bytes(replacement, Cow::Borrowed(bytes)).into_owned()
}

#[test]
fn backspace_is_replaced_only_as_a_lone_key() {
    let ctrl_h = backspace_replacement(BackspaceMode::CtrlH);
    assert_eq!(ctrl_h, Some(&b"\x08"[..]));
    assert_eq!(sent(ctrl_h, b"\x7f"), b"\x08".to_vec());
    // Pasted or typed text that holds a DEL is sent as it is.
    assert_eq!(sent(ctrl_h, b"a\x7f"), b"a\x7f".to_vec());
    assert_eq!(sent(ctrl_h, b"x"), b"x".to_vec());
}

#[test]
fn the_default_backspace_mode_replaces_nothing() {
    assert_eq!(backspace_replacement(BackspaceMode::Backspace), None);
    assert_eq!(sent(None, b"\x7f"), b"\x7f".to_vec());
}

#[test]
fn every_other_backspace_mode_sends_its_own_bytes() {
    for mode in [
        BackspaceMode::CtrlH,
        BackspaceMode::CtrlQuestion,
        BackspaceMode::Delete,
    ] {
        assert_eq!(backspace_replacement(mode), Some(mode.bytes()));
    }
}

#[test]
fn a_socket_under_the_home_directory_is_found_on_disk() {
    let home = std::env::var_os("HOME").expect("HOME is set");
    assert_eq!(
        socket_file("~/.ssh/zap-ng-1"),
        PathBuf::from(home).join(".ssh/zap-ng-1")
    );
    assert_eq!(socket_file("/tmp/socket"), PathBuf::from("/tmp/socket"));
}

#[test]
fn the_address_names_the_user_only_when_one_is_known() {
    let mut connection = SshConnection {
        line: String::new(),
        name: "web".into(),
        host: "web.example.com".into(),
        port: 2222,
        user: Some("me".into()),
        control_path: String::new(),
        shares_connection: false,
        title: None,
        setup: SessionSetup::default(),
        backspace: BackspaceMode::Backspace,
        forwards: Vec::new(),
    };
    assert_eq!(connection.address(), "me@web.example.com:2222");
    connection.user = None;
    assert_eq!(connection.address(), "web.example.com:2222");
}
