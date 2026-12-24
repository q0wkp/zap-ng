// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::SSH_ERROR_STATUS;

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
    let settings = ResolvedSettings {
        scripts: vec![script("", "date"), script("$ ", "uptime")],
        cwd: "/srv".into(),
        behavior_on_session_end: SessionEndBehavior::Keep,
        clear_service_messages_on_connect: false,
        ..Default::default()
    };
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
    assert!(session.ssh_exited(None).is_empty());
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
    let settings = ResolvedSettings {
        clear_service_messages_on_connect: false,
        scripts: vec![
            script("", "date"),
            script("Password:", "secret"),
            script("", "late"),
        ],
        ..Default::default()
    };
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
    assert_eq!(session.ssh_exited(None), [SessionEffect::CloseTab]);
    assert_eq!(session.state(), SessionState::Closed);
    assert!(session.end().is_some_and(|end| end.was_open));

    let (mut session, _) = open(setup(SessionEndBehavior::Reconnect));
    assert_eq!(
        session.ssh_exited(Some(0)),
        [SessionEffect::ReconnectAfter {
            attempt: 1,
            delay: Duration::from_secs(1)
        }]
    );

    let (mut session, _) = open(setup(SessionEndBehavior::Keep));
    assert!(session.ssh_exited(None).is_empty());
    assert!(session.offers_reconnect());
    // The next key connects again, and only that one.
    assert_eq!(session.key_pressed(), [SessionEffect::Reconnect]);
    assert!(session.key_pressed().is_empty());
}

#[test]
fn auto_closes_the_tab_only_when_the_session_was_ended_from_inside() {
    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.input("ls\r");
    // The remote shell ended with a status of its own.
    assert!(session.ssh_exited(Some(1)).is_empty());
    assert!(session.offers_reconnect());

    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.input("exit\r");
    assert_eq!(session.ssh_exited(None), [SessionEffect::CloseTab]);

    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.input("\x04");
    assert_eq!(session.ssh_exited(None), [SessionEffect::CloseTab]);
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
    assert!(session.ssh_exited(None).is_empty());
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
    assert!(session.ssh_exited(None).is_empty());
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
    let effects = session.ssh_exited(None);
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
    // Its ssh is ended by its process: keys typed into the session would be read by the
    // program that runs in it.
    assert_eq!(session.request_reconnect(), [SessionEffect::EndSsh]);
    // Whatever the profile says about a session's end.
    assert_eq!(session.ssh_exited(None), [SessionEffect::Reconnect]);
    assert!(!session.offers_reconnect());
}

#[test]
fn reconnecting_a_closed_session_starts_at_once() {
    let (mut session, _) = open(setup(SessionEndBehavior::Keep));
    session.ssh_exited(None);
    assert_eq!(session.request_reconnect(), [SessionEffect::Reconnect]);
    // The key that would have reconnected no longer does.
    assert!(session.key_pressed().is_empty());
}

#[test]
fn a_session_disconnected_by_hand_leaves_its_tab_at_the_local_shell() {
    use SessionEndBehavior::*;
    for behavior in [Auto, Keep, Reconnect, Close] {
        let (mut session, _) = open(setup(behavior));
        assert_eq!(session.disconnect(), [SessionEffect::EndSsh]);
        assert!(session.ssh_exited(None).is_empty());
        // A key typed there goes to the shell and connects nothing.
        assert!(!session.offers_reconnect());
        assert!(session.key_pressed().is_empty());
        // Nothing is left to disconnect.
        assert!(session.disconnect().is_empty());
        // Reconnect still connects it again.
        assert_eq!(session.request_reconnect(), [SessionEffect::Reconnect]);
    }
}

#[test]
fn an_attempt_disconnected_before_it_opened_leaves_the_tab_at_the_local_shell() {
    let mut session = Session::new(setup(SessionEndBehavior::Reconnect));
    session.command_started();
    assert_eq!(session.disconnect(), [SessionEffect::EndSsh]);
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
    assert!(!session.offers_reconnect());
}

#[test]
fn a_disconnect_calls_off_a_reconnect_that_waits_for_ssh_to_end() {
    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    assert_eq!(session.request_reconnect(), [SessionEffect::EndSsh]);
    assert_eq!(session.disconnect(), [SessionEffect::EndSsh]);
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());

    // The other way round, the later command counts too.
    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.disconnect();
    session.request_reconnect();
    assert_eq!(
        session.ssh_exited(Some(SSH_ERROR_STATUS)),
        [SessionEffect::Reconnect]
    );
}

#[test]
fn a_disconnect_after_the_connection_was_lost_stops_the_tries() {
    // The connection was lost while the user was being asked.
    let mut session = lost(SessionEndBehavior::Auto);
    assert!(session.disconnect().is_empty());
    assert_eq!(session.retry(), None);
    assert!(session.reconnect_due(1).is_empty());
    assert!(session.key_pressed().is_empty());

    // It ended without being tried again: the next key no longer connects.
    let (mut session, _) = open(setup(SessionEndBehavior::Keep));
    session.ssh_exited(Some(SSH_ERROR_STATUS));
    assert!(session.offers_reconnect());
    assert!(session.disconnect().is_empty());
    assert!(session.key_pressed().is_empty());
}

#[test]
fn a_disconnect_while_an_attempt_runs_stops_the_tries() {
    let mut session = lost(SessionEndBehavior::Auto);
    assert_eq!(session.reconnect_due(1), [SessionEffect::Reconnect]);
    session.restart();
    session.command_started();
    // The attempt is ended by its process: nothing is typed into it.
    assert_eq!(session.disconnect(), [SessionEffect::EndSsh]);
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
    assert_eq!(session.retry(), None);
    assert!(!session.offers_reconnect());
}

#[test]
fn stopping_an_attempt_that_has_just_opened_ends_it_and_types_nothing() {
    let mut session = Session::new(SessionSetup {
        after_login: Some("zmx attach api".into()),
        ..setup(SessionEndBehavior::Auto)
    });
    session.command_started();
    assert_eq!(session.disconnect(), [SessionEffect::EndSsh]);
    assert!(session.ends_before_login());
    // It logs in before the signal reaches it.
    let now = Instant::now();
    session.output(b"me@web:~$ ", now, prompt);
    let typed = |effects: Vec<SessionEffect>| {
        effects
            .into_iter()
            .any(|effect| matches!(effect, SessionEffect::Type(_)))
    };
    assert!(!typed(session.opened(now, prompt)));
    assert!(!typed(session.output(b"me@web:~$ ", now, prompt)));
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
    assert_eq!(session.retry(), None);
    assert!(!session.offers_reconnect());
}

#[test]
fn an_attempt_stopped_before_its_command_ran_ends_as_soon_as_it_runs() {
    let mut session = lost(SessionEndBehavior::Auto);
    assert_eq!(session.reconnect_due(1), [SessionEffect::Reconnect]);
    session.restart();
    // The local shell has not been given the command line yet: there is no ssh to end.
    assert!(session.disconnect().is_empty());
    assert_eq!(session.retry(), None);
    assert!(!session.ends_before_login());
    assert_eq!(session.command_started(), [SessionEffect::EndSsh]);
    assert!(session.ends_before_login());
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
    assert!(!session.offers_reconnect());
    // The next connection is the user's own again.
    assert!(session.command_started().is_empty());
    assert!(!session.disconnected_by_hand());
}

#[test]
fn a_disconnect_asks_nothing_about_a_changed_host_key() {
    let mut session = Session::new(setup(SessionEndBehavior::Auto));
    session.command_started();
    session.output(CHANGED.as_bytes(), Instant::now(), prompt);
    session.disconnect();
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
}

#[test]
fn a_disconnect_does_not_outlast_its_connection() {
    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.disconnect();
    session.ssh_exited(Some(SSH_ERROR_STATUS));
    assert!(session.disconnected_by_hand());
    // The next connection, lost by itself, is connected again.
    session.command_started();
    assert!(!session.disconnected_by_hand());
    session.opened(Instant::now(), prompt);
    assert_eq!(
        session.ssh_exited(Some(SSH_ERROR_STATUS)),
        [SessionEffect::ReconnectAfter {
            attempt: 1,
            delay: Duration::from_secs(1)
        }]
    );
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
    session.ssh_exited(None);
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
    assert_eq!(session.ssh_exited(None), [SessionEffect::CloseTab]);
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
    assert_eq!(forwards.active(), std::slice::from_ref(&configured));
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

/// A session of `behavior` whose connection was lost: ssh ended with its own error.
fn lost(behavior: SessionEndBehavior) -> Session {
    let (mut session, _) = open(setup(behavior));
    session.input("ls\r");
    let effects = session.ssh_exited(Some(SSH_ERROR_STATUS));
    assert_eq!(
        effects,
        [SessionEffect::ReconnectAfter {
            attempt: 1,
            delay: Duration::from_secs(1)
        }]
    );
    session
}

/// Starts the attempt that was due and lets it fail without connecting.
fn fail_attempt(session: &mut Session, attempt: u32, output: &[u8]) -> Vec<SessionEffect> {
    assert_eq!(session.reconnect_due(attempt), [SessionEffect::Reconnect]);
    session.restart();
    session.command_started();
    session.output(output, Instant::now(), prompt);
    session.ssh_exited(Some(SSH_ERROR_STATUS))
}

#[test]
fn a_lost_connection_is_tried_again_until_one_opens() {
    let mut session = lost(SessionEndBehavior::Auto);
    assert_eq!(session.retry(), Some(1));
    assert!(!session.offers_reconnect());
    let refused = b"ssh: connect to host web port 22: Connection refused\r\n";
    for attempt in 1..=7 {
        assert_eq!(
            fail_attempt(&mut session, attempt, refused),
            [SessionEffect::ReconnectAfter {
                attempt: attempt + 1,
                delay: reconnect_delay(attempt + 1)
            }]
        );
    }
    assert_eq!(reconnect_delay(8), Duration::from_secs(30));
    // An attempt that opens ends the tries.
    assert_eq!(session.reconnect_due(8), [SessionEffect::Reconnect]);
    session.restart();
    session.command_started();
    session.opened(Instant::now(), prompt);
    assert_eq!(session.retry(), None);
    // Lost again, it starts from the first wait.
    session.input("ls\r");
    assert_eq!(
        session.ssh_exited(Some(SSH_ERROR_STATUS)),
        [SessionEffect::ReconnectAfter {
            attempt: 1,
            delay: Duration::from_secs(1)
        }]
    );
}

#[test]
fn the_waits_grow_and_stop_growing() {
    let delays: Vec<u64> = (1..=8)
        .map(|attempt| reconnect_delay(attempt).as_secs())
        .collect();
    assert_eq!(delays, [1, 2, 4, 8, 15, 30, 30, 30]);
}

#[test]
fn keep_and_close_are_not_tried_again_by_themselves() {
    let (mut session, _) = open(setup(SessionEndBehavior::Keep));
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
    assert!(session.offers_reconnect());
    let (mut session, _) = open(setup(SessionEndBehavior::Close));
    assert_eq!(
        session.ssh_exited(Some(SSH_ERROR_STATUS)),
        [SessionEffect::CloseTab]
    );
}

#[test]
fn ctrl_c_that_stops_an_ssh_without_a_terminal_is_no_lost_connection() {
    let (mut session, _) = open(SessionSetup {
        interrupt_ends_ssh: true,
        ..setup(SessionEndBehavior::Auto)
    });
    session.input("\x03");
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
    assert_eq!(session.retry(), None);
    // With a remote terminal, ctrl-c went to the remote program: ssh's end is the network's.
    let (mut session, _) = open(setup(SessionEndBehavior::Auto));
    session.input("\x03");
    assert_eq!(
        session.ssh_exited(Some(SSH_ERROR_STATUS)),
        [SessionEffect::ReconnectAfter {
            attempt: 1,
            delay: Duration::from_secs(1)
        }]
    );
}

#[test]
fn ctrl_c_in_an_attempt_stops_the_tries() {
    let mut session = lost(SessionEndBehavior::Auto);
    assert_eq!(session.reconnect_due(1), [SessionEffect::Reconnect]);
    session.restart();
    session.command_started();
    session.input("\x03");
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
    assert_eq!(session.retry(), None);
}

#[test]
fn a_refusal_stops_the_tries_and_says_why() {
    let mut session = lost(SessionEndBehavior::Auto);
    let effects = fail_attempt(
        &mut session,
        1,
        b"me@web: Permission denied (publickey,password).\r\n",
    );
    assert!(effects.is_empty());
    assert_eq!(session.retry(), None);
    assert!(session.offers_reconnect());

    let mut session = lost(SessionEndBehavior::Auto);
    let effects = fail_attempt(&mut session, 1, CHANGED.as_bytes());
    assert!(matches!(
        effects.as_slice(),
        [SessionEffect::AskChangedHostKey(_)]
    ));
    assert_eq!(session.retry(), None);
}

#[test]
fn a_key_while_waiting_connects_at_once() {
    let mut session = lost(SessionEndBehavior::Auto);
    assert_eq!(session.key_pressed(), [SessionEffect::Reconnect]);
    // The tries go on if it fails.
    assert_eq!(session.retry(), Some(1));
}

#[test]
fn a_disconnect_by_hand_is_not_tried_again() {
    let (mut session, _) = open(setup(SessionEndBehavior::Reconnect));
    session.disconnect();
    assert!(session.ssh_exited(Some(SSH_ERROR_STATUS)).is_empty());
    assert_eq!(session.retry(), None);
}
