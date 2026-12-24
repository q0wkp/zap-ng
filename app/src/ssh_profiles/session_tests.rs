// SPDX-FileCopyrightText: 2026 q0wkp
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

#[test]
fn a_line_for_the_remote_shell_is_never_typed_into_a_running_program() {
    use warpui::App;

    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let written = record_pty_writes(&mut app, &terminal);
        // A program has the terminal, as vim or an agent does.
        terminal.update(&mut app, |view, _| {
            view.model.lock().simulate_long_running_block("vim", "");
        });

        let id = terminal.id();
        let ran = SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            assert!(!sessions.is_at_idle_remote_prompt(id, ctx));
            sessions.run_in_remote_shell(id, "zmx attach api", ctx)
        });

        assert!(!ran, "nothing waits for a line at a prompt");
        assert!(
            written.borrow().is_empty(),
            "the line was written into the program: {:?}",
            written.borrow()
        );
        terminal.read(&app, |view, ctx| {
            assert!(view.input().as_ref(ctx).buffer_text(ctx).is_empty());
            assert!(!view.has_pending_command_or_awaiting_completion(ctx));
        });
    })
}

#[test]
fn reconnecting_a_running_session_writes_nothing_into_the_terminal() {
    use warpui::App;

    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let written = record_pty_writes(&mut app, &terminal);
        // A program has the session, as an agent inside zmx does: it would read every key.
        terminal.update(&mut app, |view, _| {
            view.model
                .lock()
                .simulate_long_running_block("ssh web.example.com", "");
        });

        let id = terminal.id();
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| sessions.reconnect(id, ctx));

        assert!(
            written.borrow().is_empty(),
            "reconnecting wrote into the session: {:?}",
            written.borrow()
        );
        // The session is still the running one: it connects again once its ssh has ended.
        SshSessions::handle(&app).read(&app, |sessions, _| {
            assert!(
                sessions
                    .session(id)
                    .is_some_and(|session| session.is_running())
            );
        });
    })
}

#[test]
fn disconnecting_a_running_session_writes_nothing_into_the_terminal() {
    use warpui::App;

    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let written = record_pty_writes(&mut app, &terminal);

        let id = terminal.id();
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| sessions.disconnect(id, ctx));

        assert!(
            written.borrow().is_empty(),
            "disconnecting wrote into the session: {:?}",
            written.borrow()
        );
    })
}

#[test]
fn a_disconnect_answered_after_the_connection_was_lost_stops_the_wait() {
    use warpui::App;

    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let written = record_pty_writes(&mut app, &terminal);
        let id = terminal.id();
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            // The connection is lost while the question is on the screen.
            let tracked = sessions.sessions.get_mut(&id).expect("the session");
            let effects = tracked.session.ssh_exited(Some(255));
            sessions.apply(id, effects, ctx);
            assert!(sessions.session(id).unwrap().waits_for_retry());

            sessions.disconnect(id, ctx);

            let session = sessions.session(id).expect("the session");
            assert!(!session.waits_for_retry());
            assert!(!session.offers_reconnect());
            assert_eq!(session.retry_in(), None);
        });
        assert!(written.borrow().is_empty());
    })
}
