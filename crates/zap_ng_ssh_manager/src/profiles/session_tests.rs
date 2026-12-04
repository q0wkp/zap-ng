// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

// The text is that of OpenSSH 9.6p1.
const CHANGED: &str = "@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\r\nThe fingerprint for the ED25519 key sent by the remote host is\r\nSHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE.\r\nOffending ECDSA key in /home/me/.ssh/known_hosts:12\r\nHost key for [web.example.com]:2222 has changed and you have requested strict checking.\r\nHost key verification failed.\r\n";

fn script(expect: &str, send: &str) -> LoginScript {
    LoginScript {
        expect: expect.into(),
        send: send.into(),
        ..Default::default()
    }
}

fn setup(behavior: SessionEndBehavior) -> SessionSetup {
    SessionSetup {
        behavior,
        ..Default::default()
    }
}

fn prompt(bytes: &[u8]) -> bool {
    bytes.ends_with(b"$ ")
}

/// A session whose ssh was started and has logged in.
fn open(setup: SessionSetup) -> (Session, Instant) {
    let now = Instant::now();
    let mut session = Session::new(setup);
    session.command_started();
    session.opened(now, prompt);
    (session, now)
}

#[test]
fn the_setup_follows_the_profile() {
    let mut settings = ResolvedSettings::default();
    settings.scripts = vec![script("", "date"), script("$ ", "uptime")];
    settings.cwd = "/srv".into();
    settings.behavior_on_session_end = SessionEndBehavior::Keep;
    settings.clear_service_messages_on_connect = false;
    let setup = SessionSetup::of(&settings);
    assert_eq!(setup.after_login.as_deref(), Some("date;  cd -- /srv"));
    assert_eq!(setup.behavior, SessionEndBehavior::Keep);
    assert!(!setup.clear_on_connect);
    assert_eq!(setup.scripts.len(), 2);
}

#[test]
fn nothing_happens_before_ssh_is_started() {
    let mut session = Session::new(SessionSetup {
        scripts: vec![script("login:", "me")],
        ..Default::default()
    });
    assert_eq!(session.state(), SessionState::Connecting);
    assert!(!session.is_running());
    assert!(session.output(b"login:", Instant::now(), prompt).is_empty());
    assert!(session.opened(Instant::now(), prompt).is_empty());
    assert!(session.ssh_exited().is_empty());
    assert_eq!(session.state(), SessionState::Connecting);
}

#[test]
fn opening_clears_the_connection_log_when_the_profile_says_so() {
    let now = Instant::now();
    let mut session = Session::new(SessionSetup {
        clear_on_connect: true,
        ..Default::default()
    });
    session.command_started();
    assert_eq!(session.opened(now, prompt), [SessionEffect::ClearTerminal]);
    assert_eq!(session.state(), SessionState::Open);
    // Only once.
    assert!(session.opened(now, prompt).is_empty());

    let mut session = Session::new(SessionSetup::default());
    session.command_started();
    assert!(session.opened(now, prompt).is_empty());
}

#[test]
fn scripts_that_wait_are_typed_when_their_output_shows_and_the_others_with_the_line_after_login() {
    let now = Instant::now();
    let mut settings = ResolvedSettings::default();
    settings.clear_service_messages_on_connect = false;
    settings.scripts = vec![
        script("", "date"),
        script("Password:", "secret"),
        script("", "late"),
    ];
    let mut session = Session::new(SessionSetup::of(&settings));
    session.command_started();
    assert!(session.output(b"Welcome\r\n", now, prompt).is_empty());
    assert!(session.opened(now, prompt).is_empty());
    // The prompt: the line after login holds the script that waits for nothing, once.
    assert_eq!(
        session.output(b"me@web:~$ ", now, prompt),
        [SessionEffect::Type("date\n".into())]
    );
    assert!(session.output(b"me@web:~$ ", now, prompt).is_empty());
    // The script that waits, and with it the one after it.
    assert_eq!(
        session.output(b"sudo\r\nPassword:", now, prompt),
        [
            SessionEffect::Type("secret\n".into()),
            SessionEffect::Type("late\n".into())
        ]
    );
    assert!(session.output(b"Password:", now, prompt).is_empty());
}

#[test]
fn a_prompt_that_came_just_before_the_connection_was_seen_open_counts() {
    let now = Instant::now();
    let mut session = Session::new(SessionSetup {
        after_login: Some("cd /srv".into()),
        clear_on_connect: true,
        ..Default::default()
    });
    session.command_started();
    assert!(session.output(b"me@web:~$ ", now, prompt).is_empty());
    assert_eq!(
        session.opened(now, prompt),
        [
            SessionEffect::ClearTerminal,
            SessionEffect::Type("cd /srv\n".into())
        ]
    );
}

#[test]
fn the_line_after_login_is_given_up_when_no_prompt_shows_in_time() {
    let now = Instant::now();
    let mut session = Session::new(SessionSetup {
        after_login: Some("cd /srv".into()),
        ..Default::default()
    });
    session.command_started();
    session.opened(now, prompt);
    let late = now + Duration::from_secs(31);
    assert!(session.output(b"me@web:~$ ", late, prompt).is_empty());
    assert!(session.output(b"me@web:~$ ", now, prompt).is_empty());
}

#[test]
fn an_open_session_ends_as_the_profile_says() {
    let (mut session, _) = open(setup(SessionEndBehavior::Close));
    assert_eq!(session.ssh_exited(), [SessionEffect::CloseTab]);
    assert_eq!(session.state(), SessionState::Closed);
    assert!(session.end().is_some_and(|end| end.was_open));

    let (mut session, _) = open(setup(SessionEndBehavior::Reconnect));
    assert_eq!(session.ssh_exited(), [SessionEffect::Reconnect]);

    let (mut session, _) = open(setup(SessionEndBehavior::Keep));
    assert!(session.ssh_exited().is_empty());
    assert!(session.offers_reconnect());
    // The next key connects again, and only that one.
    assert_eq!(session.key_pressed(), [SessionEffect::Reconnect]);
    assert!(session.key_pressed().is_empty());
}

#[test]
fn auto_closes_the_tab_only_when_the_session_was_ended_from_inside() {
    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.input("ls\r");
    assert!(session.ssh_exited().is_empty());
    assert!(session.offers_reconnect());

    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.input("exit\r");
    assert_eq!(session.ssh_exited(), [SessionEffect::CloseTab]);

    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.input("\x04");
    assert_eq!(session.ssh_exited(), [SessionEffect::CloseTab]);
}

#[test]
fn a_connection_that_failed_keeps_the_tab_and_says_why() {
    let mut session = Session::new(setup(SessionEndBehavior::Close));
    session.command_started();
    session.output(
        b"me@web: Permission denied (publickey,password).\r\n",
        Instant::now(),
        prompt,
    );
    assert!(session.ssh_exited().is_empty());
    assert!(session.offers_reconnect());
    let end = session.end().expect("an end");
    assert!(!end.was_open);
    assert!(end.rejected);
    assert_eq!(end.changed_host_key, None);
}

#[test]
fn words_of_refusal_inside_an_open_session_are_not_ssh_s() {
    let (mut session, now) = open(setup(SessionEndBehavior::Keep));
    session.output(b"Permission denied (publickey).\r\n", now, prompt);
    session.output(CHANGED.as_bytes(), now, prompt);
    assert!(session.ssh_exited().is_empty());
    let end = session.end().expect("an end");
    assert!(!end.rejected);
    assert_eq!(end.changed_host_key, None);
}

#[test]
fn a_changed_host_key_is_asked_about_when_ssh_has_refused() {
    let mut session = Session::new(setup(SessionEndBehavior::Auto));
    session.command_started();
    let now = Instant::now();
    // The warning arrives in pieces.
    let (first, second) = CHANGED.split_at(120);
    assert!(session.output(first.as_bytes(), now, prompt).is_empty());
    assert!(session.output(second.as_bytes(), now, prompt).is_empty());
    let effects = session.ssh_exited();
    let [SessionEffect::AskChangedHostKey(changed)] = effects.as_slice() else {
        panic!("expected the question about the key, got {effects:?}");
    };
    assert_eq!(changed.host, "[web.example.com]:2222");
    assert_eq!(changed.line, 12);
    assert!(session.offers_reconnect());
    assert_eq!(
        session.end().and_then(|end| end.changed_host_key.clone()),
        Some(changed.clone())
    );
}

#[test]
fn reconnecting_a_running_session_ends_it_first() {
    let (mut session, _) = open(setup(SessionEndBehavior::Close));
    assert_eq!(
        session.request_reconnect(false),
        [SessionEffect::Type(DISCONNECT_KEYS.into())]
    );
    // Whatever the profile says about a session's end.
    assert_eq!(session.ssh_exited(), [SessionEffect::Reconnect]);
    assert!(!session.offers_reconnect());
}

#[test]
fn reconnecting_a_closed_session_starts_at_once() {
    let (mut session, _) = open(setup(SessionEndBehavior::Keep));
    session.ssh_exited();
    assert_eq!(session.request_reconnect(false), [SessionEffect::Reconnect]);
    // The key that would have reconnected no longer does.
    assert!(session.key_pressed().is_empty());
}

#[test]
fn a_session_disconnected_by_hand_keeps_its_tab() {
    let (mut session, _) = open(setup(SessionEndBehavior::Close));
    assert_eq!(
        session.disconnect(true),
        [SessionEffect::Type(DISCONNECT_KEYS_AT_EMPTY_PROMPT.into())]
    );
    assert!(session.ssh_exited().is_empty());
    assert!(session.offers_reconnect());
    // Nothing is left to disconnect.
    assert!(session.disconnect(false).is_empty());
}

#[test]
fn a_new_attempt_starts_over() {
    let now = Instant::now();
    let mut session = Session::new(SessionSetup {
        scripts: vec![script("login:", "me")],
        behavior: SessionEndBehavior::Keep,
        ..Default::default()
    });
    session.command_started();
    assert_eq!(
        session.output(b"login:", now, prompt),
        [SessionEffect::Type("me\n".into())]
    );
    session.input("exit\r");
    session.ssh_exited();
    assert!(session.end().is_some());

    // The same command line run again in the tab is a new attempt.
    session.command_started();
    assert_eq!(session.state(), SessionState::Connecting);
    assert!(session.is_running());
    assert!(session.end().is_none());
    assert!(!session.offers_reconnect());
    assert_eq!(
        session.output(b"login:", now, prompt),
        [SessionEffect::Type("me\n".into())]
    );

    session.restart_with(setup(SessionEndBehavior::Close));
    session.command_started();
    session.opened(now, prompt);
    assert_eq!(session.ssh_exited(), [SessionEffect::CloseTab]);
}

#[test]
fn the_form_for_a_forward_reads_its_ports() {
    let fields = ForwardFields::default();
    assert_eq!(fields.forward(), Some(ForwardedPort::default()));
    assert_eq!(ForwardFields::from(&ForwardedPort::default()), fields);

    let bad = ForwardFields {
        port: "http".into(),
        target_port: "70000".into(),
        ..ForwardFields::default()
    };
    assert_eq!(bad.errors(), [ForwardField::Port, ForwardField::TargetPort]);
    assert_eq!(bad.forward(), None);

    // A dynamic forward has no target, whatever its fields hold.
    let dynamic = ForwardFields {
        kind: ForwardType::Dynamic,
        host: " 127.0.0.1 ".into(),
        port: " 1080 ".into(),
        target_port: "x".into(),
        description: " proxy ".into(),
        ..ForwardFields::default()
    };
    assert_eq!(
        dynamic.forward(),
        Some(ForwardedPort {
            kind: ForwardType::Dynamic,
            host: "127.0.0.1".into(),
            port: 1080,
            target_address: String::new(),
            target_port: 0,
            description: "proxy".into(),
        })
    );
}

#[test]
fn a_connection_lists_each_forward_once() {
    let configured = ForwardedPort::default();
    let mut forwards = Forwards::new(&[configured.clone(), configured.clone()]);
    assert_eq!(forwards.active(), [configured.clone()]);
    // The description does not make it another forward.
    let described = ForwardedPort {
        description: "web".into(),
        ..configured.clone()
    };
    assert!(forwards.contains(&described));
    assert!(!forwards.add(described.clone()));
    let other = ForwardedPort {
        port: 9000,
        ..configured.clone()
    };
    assert!(forwards.add(other.clone()));
    assert!(forwards.remove(&described));
    assert!(!forwards.remove(&described));
    assert_eq!(forwards.active(), [other]);
}
