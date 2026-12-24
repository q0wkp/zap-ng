// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: added a test that a local SSH command follows the session tree; renamed the Warp and Zap names to ZapNG.

use std::collections::HashMap;
use std::sync::Arc;

use warpui::elements::Empty;
use warpui::platform::WindowStyle;
use warpui::{App, AppContext, Element, Entity, ModelHandle, TypedActionView, View, ViewContext};

use super::command_executor::testing::TestCommandExecutor;
use super::{BootstrapSessionType, Session, SessionId, SessionInfo, Sessions, SessionsEvent};
use crate::terminal::model::terminal_model::SubshellInitializationInfo;
use crate::terminal::ssh::util::parse_interactive_ssh_command;

struct TestView {
    events: Vec<SessionsEvent>,
}

impl Entity for TestView {
    type Event = usize;
}

impl View for TestView {
    fn render<'a>(&self, _: &AppContext) -> Box<dyn Element> {
        Empty::new().finish()
    }

    fn ui_name() -> &'static str {
        "TestView"
    }
}

impl TypedActionView for TestView {
    type Action = ();
}

impl TestView {
    fn new(model: ModelHandle<Sessions>, ctx: &mut ViewContext<Self>) -> Self {
        ctx.subscribe_to_model(&model, |me, _, event, _| {
            me.events.push(event.to_owned());
        });
        Self { events: Vec::new() }
    }
}

#[test]
fn test_set_env_var_emits_event() {
    App::test((), |mut app| async move {
        let model_handle = app.add_model(|_| Sessions::new_for_test());
        let session_id: SessionId = 0.into();
        let (_, view_handle) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            TestView::new(model_handle.clone(), ctx)
        });
        view_handle.read(&app, |view, _ctx| {
            assert!(view.events.is_empty());
        });
        model_handle.update(&mut app, |sessions, ctx| {
            let new_vars = HashMap::from_iter([("foo".to_string(), "bar".to_string())]);
            sessions.set_env_vars_for_session(session_id, new_vars, ctx)
        });

        view_handle.read(&app, |view, _ctx| {
            assert_eq!(view.events.len(), 1);
            let expected_session_id = session_id;
            let event = view.events.first().expect("checked length already");
            if let SessionsEvent::EnvironmentVariablesUpdated { session_id } = event {
                assert_eq!(*session_id, expected_session_id);
            } else {
                assert!(matches!(
                    event,
                    SessionsEvent::EnvironmentVariablesUpdated { .. }
                ));
            }
        });
    });
}

#[test]
fn test_set_env_var_emits_no_event_when_no_change() {
    App::test((), |mut app| async move {
        let model_handle = app.add_model(|_| Sessions::new_for_test());
        let session_id: SessionId = 0.into();
        let (_, view_handle) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            TestView::new(model_handle.clone(), ctx)
        });
        view_handle.read(&app, |view, _ctx| {
            assert!(view.events.is_empty());
        });
        model_handle.update(&mut app, |sessions, ctx| {
            let new_vars = HashMap::from_iter([("foo".to_string(), "bar".to_string())]);
            sessions.set_env_vars_for_session(session_id, new_vars, ctx)
        });

        view_handle.read(&app, |view, _ctx| {
            assert_eq!(view.events.len(), 1);
        });

        model_handle.update(&mut app, |sessions, ctx| {
            let new_vars = HashMap::from_iter([("foo".to_string(), "bar".to_string())]);
            sessions.set_env_vars_for_session(session_id, new_vars, ctx)
        });

        view_handle.read(&app, |view, _ctx| {
            assert_eq!(view.events.len(), 1);
        });
    });
}

#[test]
fn local_ssh_command_follows_the_session_tree() {
    let subshell_info = |command: &str| SubshellInitializationInfo {
        spawning_command: command.to_owned(),
        was_triggered_by_rc_file_snippet: false,
        env_var_collection_name: None,
        warpified_for_zmx: false,
        is_bootstrapped: false,
        ssh_connection_info: parse_interactive_ssh_command(command),
    };
    let remote = |id: u64, spawning_session_id: u64| SessionInfo {
        session_type: BootstrapSessionType::WarpifiedRemote,
        spawning_session_id: Some(SessionId::from(spawning_session_id)),
        ..SessionInfo::new_for_test().with_id(id)
    };

    let mut sessions = Sessions::new_for_test();
    sessions.register_session_for_test(SessionInfo::new_for_test().with_id(1));
    // `ssh` run through the SSH wrapper in the local session.
    sessions.register_session_for_test(SessionInfo {
        ssh_wrapper_command: Some("ssh -p 2222 me@a".to_owned()),
        ..remote(2, 1)
    });
    // A subshell inside it, e.g. `sudo -s`.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(subshell_info("sudo -s")),
        ..remote(3, 2)
    });
    // A nested `ssh` from the remote host.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(subshell_info("ssh b")),
        ..remote(4, 3)
    });
    // `ssh` warpified as a subshell from the local session.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(subshell_info("ssh c")),
        ..remote(5, 1)
    });
    // A local subshell.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(subshell_info("bash")),
        spawning_session_id: Some(SessionId::from(1)),
        ..SessionInfo::new_for_test().with_id(6)
    });

    let command = |id: u64| sessions.local_ssh_command(SessionId::from(id));
    assert_eq!(command(1), None);
    assert_eq!(command(2).as_deref(), Some("ssh -p 2222 me@a"));
    assert_eq!(command(3).as_deref(), Some("ssh -p 2222 me@a"));
    assert_eq!(command(4), None);
    assert_eq!(command(5).as_deref(), Some("ssh c"));
    assert_eq!(command(6), None);
    assert_eq!(command(7), None);
}

#[test]
fn test_malicious_histfile_path_does_not_execute_injected_commands() {
    App::test((), |_app| async move {
        // If escaping is missing, `touch /tmp/warp_injection_test` would execute
        // as a side effect of reading history.
        let marker = "/tmp/warp_injection_test";
        // Clean up in case a previous broken run left the marker.
        let _ = std::fs::remove_file(marker);

        let malicious_histfile = format!("/tmp/x'; touch {marker}; echo '");

        let session_info = SessionInfo::new_for_test()
            .with_session_type(BootstrapSessionType::WarpifiedRemote)
            .with_histfile(Some(malicious_histfile));
        let session = Session::new(session_info, Arc::new(TestCommandExecutor::default()));

        // read_history for a WarpifiedRemote session calls read_history_from_file,
        // which builds `cat '{escaped_path}'` and executes it via TestCommandExecutor
        let _ = session.read_history().await;

        assert!(
            !std::path::Path::new(marker).exists(),
            "Injected command executed — escaping regression!"
        );
    });
}

#[test]
fn only_shells_of_the_same_host_and_user_stay_with_the_first_remote_login() {
    let entered_by = |command: &str, for_zmx: bool| SubshellInitializationInfo {
        spawning_command: command.to_owned(),
        was_triggered_by_rc_file_snippet: false,
        env_var_collection_name: None,
        warpified_for_zmx: for_zmx,
        is_bootstrapped: false,
        ssh_connection_info: parse_interactive_ssh_command(command),
    };
    let remote = |id: u64, spawning_session_id: u64, host: &str, user: &str| SessionInfo {
        session_type: BootstrapSessionType::WarpifiedRemote,
        spawning_session_id: Some(SessionId::from(spawning_session_id)),
        ..SessionInfo::new_for_test()
            .with_id(id)
            .with_hostname(host.to_owned())
            .with_user(user.to_owned())
    };

    let mut sessions = Sessions::new_for_test();
    sessions.register_session_for_test(SessionInfo::new_for_test().with_id(1));
    // The shell `ssh web` reached from the local shell.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("ssh web", false)),
        ..remote(2, 1, "web", "me")
    });
    // The shell of a zmx session there, and a plain shell started in that one.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("zmx attach dev", true)),
        ..remote(3, 2, "web", "me")
    });
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("bash -l", false)),
        ..remote(4, 3, "web", "me")
    });
    // Another ssh from the host, to a second host.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("ssh db", false)),
        ..remote(5, 2, "db", "me")
    });
    // A shell on the second host, and the shell of a zmx session there.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("zsh", false)),
        ..remote(6, 5, "db", "me")
    });
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("zmx attach dev", true)),
        ..remote(7, 5, "db", "me")
    });
    // An alias for an ssh to a host that reports the same name and user.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("standby", false)),
        ..remote(8, 2, "web", "me")
    });
    // Another user on the host.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("sudo -s", false)),
        ..remote(9, 2, "web", "root")
    });
    // A shell that reports another host though a shell's name started it.
    sessions.register_session_for_test(SessionInfo {
        subshell_info: Some(entered_by("bash", false)),
        ..remote(10, 2, "box", "me")
    });
    // A remote session started from none that is known.
    sessions.register_session_for_test(SessionInfo {
        spawning_session_id: None,
        ..remote(11, 1, "web", "me")
    });

    let stays = |id: u64| sessions.stays_with_first_remote_login(SessionId::from(id));
    assert!(stays(2));
    assert!(stays(3));
    assert!(stays(4));
    assert!(!stays(5), "a second host");
    assert!(!stays(6), "a shell on the second host");
    assert!(!stays(7), "a zmx session of the second host");
    assert!(!stays(8), "a command that is no shell");
    assert!(!stays(9), "another user");
    assert!(!stays(10), "another host name");
    assert!(!stays(11), "started from no known session");
    assert!(!stays(1), "the local shell is no remote login");
    assert!(!stays(12), "a session not known here");
}
