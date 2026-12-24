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
        configured_args: None,
    };
    assert_eq!(connection.address(), "me@web.example.com:2222");
    connection.user = None;
    assert_eq!(connection.address(), "web.example.com:2222");
}

#[test]
fn an_answered_question_does_not_keep_an_ssh_without_a_terminal_from_being_logged_in() {
    let long = Duration::from_secs(60);
    let asked = "\rme@web.lan's password: ";
    let answered = "\rme@web.lan's password: \r\n";
    // However long the question waits, it is not logged in.
    assert!(!is_quiet_login(asked, long, long));
    // Answered: logged in once the server had the time to say that the password is wrong.
    assert!(!is_quiet_login(answered, long, Duration::from_secs(3)));
    assert!(is_quiet_login(answered, long, ANSWERED_LOGIN));
    // Rejected: ssh asks again.
    let rejected = format!("{answered}Permission denied, please try again.\r\n{asked}");
    assert!(!is_quiet_login(&rejected, long, long));
    // One that asked nothing is taken for logged in soon, whatever its remote shell prints.
    assert!(!is_quiet_login("", Duration::from_secs(1), long));
    assert!(is_quiet_login("", QUIET_LOGIN, long));
    assert!(is_quiet_login("Welcome\r\n", QUIET_LOGIN, Duration::ZERO));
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
            assert!(!sessions.is_at_idle_remote_prompt(id, None, ctx));
            sessions.run_in_remote_shell(id, None, "zmx attach api", ctx)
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

/// Has the connection of the session in the terminal `id` lost, and the attempt to connect
/// again begun; its ssh runs when `started`.
fn begin_attempt(
    sessions: &mut SshSessions,
    id: EntityId,
    started: bool,
    ctx: &mut ModelContext<SshSessions>,
) {
    let tracked = sessions.sessions.get_mut(&id).expect("the session");
    let effects = tracked.session.ssh_exited(Some(255));
    sessions.apply(id, effects, ctx);
    let tracked = sessions.sessions.get_mut(&id).expect("the session");
    tracked.session.restart();
    if started {
        assert!(tracked.session.command_started().is_empty());
    }
}

/// A shell on a pseudo-terminal of its own that runs `script` with job control, as the local
/// shell of a tab does, and the descriptor the application holds of that terminal. It is an
/// interactive one: the `sh` of macOS takes `-m` alone for nothing, and its jobs stay in its
/// own process group.
fn shell_on_a_terminal(script: &str) -> (std::process::Child, i32) {
    let (mut master, mut terminal) = (0, 0);
    // SAFETY: openpty writes the two descriptors it opens; the other arguments may be null.
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut terminal,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(opened, 0, "a pseudo-terminal");
    let mut command = command::blocking::Command::new("sh");
    command.args(["-ic", script]).env_remove("ENV");
    // SAFETY: between fork and exec only async-signal-safe calls are made.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() < 0
                || libc::ioctl(terminal, libc::TIOCSCTTY as _, 0) < 0
                || (0..3).any(|fd| libc::dup2(terminal, fd) < 0)
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let shell = command.spawn().expect("the shell starts");
    // SAFETY: the shell has its own copies; nothing here uses this one any more.
    unsafe { libc::close(terminal) };
    (shell, master)
}

#[test]
fn a_launched_ssh_that_names_no_socket_is_seen_to_log_in_by_its_terminal() {
    use warpui::App;

    use super::super::foreground::terminal_mode;
    use super::super::test_support::terminal_with_open_session;

    // What stands in for ssh first reads by the line, as while a password is asked for, and
    // takes every key itself once it is told to go on.
    let (mut shell, fd) =
        shell_on_a_terminal("sh -c 'read answer; stty -icanon -echo; exec sleep 60'; exit");
    let wait_for = move |canonical: bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !terminal_mode(fd)
            .is_some_and(|mode| mode.job_in_foreground && mode.canonical == canonical)
        {
            assert!(Instant::now() < deadline, "canonical: {canonical}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    App::test((), |mut app| async move {
        // Its control socket does not exist.
        let terminal = terminal_with_open_session(&mut app);
        let id = terminal.id();
        terminal.update(&mut app, |view, _| view.set_pty_fd_for_test(fd));
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            begin_attempt(sessions, id, true, ctx);
            assert!(!sessions.session(id).expect("the session").is_typed());
        });

        wait_for(true);
        SshSessions::handle(&app).read(&app, |sessions, ctx| {
            assert!(!sessions.terminal_tells_login(id, ctx), "ssh still asks");
        });

        // SAFETY: the test holds the descriptor, and the bytes outlive the call.
        assert_eq!(unsafe { libc::write(fd, b"\n".as_ptr().cast(), 1) }, 1);
        wait_for(false);
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            let attempt = sessions.session(id).expect("the session").attempt;
            sessions.poll_open(id, attempt, ctx);
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let state = SshSessions::handle(&app).read(&app, |sessions, _| {
                sessions.session(id).expect("the session").session.state()
            });
            if state == SessionState::Open {
                break;
            }
            assert!(Instant::now() < deadline, "still {state:?}");
            Timer::after(Duration::from_millis(50)).await;
        }
    });

    // SAFETY: the shell is the test's own; closing its terminal ends the job in it.
    unsafe { libc::close(fd) };
    let _ = shell.kill();
    let _ = shell.wait();
}

#[test]
fn only_a_socket_that_is_there_stands_for_an_open_session_of_a_profile() {
    use warpui::App;
    use zap_ng_ssh_manager::profiles::Profile;

    use super::super::test_support::terminal_with_open_session;

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let id = terminal.id();
        let profile = Profile {
            id: "p1".into(),
            ..Default::default()
        };
        terminal.update(&mut app, |view, _| {
            let line = "ssh web.example.com".to_string();
            view.set_ssh_profile_launch(SshProfileLaunch::new(&profile, None, line));
        });
        let socket_of = |app: &App| {
            SshSessions::handle(app).read(app, |sessions, ctx| {
                sessions.open_socket_of_profile("p1", ctx)
            })
        };

        // The command named no socket: its host is reached with an ssh of its own instead.
        assert_eq!(socket_of(&app), None);

        let socket = tempfile::NamedTempFile::new().expect("a stand-in for the socket");
        let path = socket.path().display().to_string();
        SshSessions::handle(&app).update(&mut app, |sessions, _| {
            let tracked = sessions.sessions.get_mut(&id).expect("the session");
            tracked.connection.control_path = path.clone();
        });
        assert_eq!(socket_of(&app), Some(path));
    })
}

/// Has a toolbar of the session in `terminal` handle `action`.
fn press_in_toolbar(
    app: &mut warpui::App,
    terminal: &ViewHandle<TerminalView>,
    action: super::super::session_toolbar::SshSessionToolbarAction,
) {
    let id = terminal.id();
    let toolbar = terminal.update(app, |_, ctx| {
        ctx.add_typed_action_view(|ctx| super::super::SshSessionToolbar::new(id, ctx))
    });
    toolbar.update(app, |toolbar, ctx| toolbar.handle_action(&action, ctx));
}

#[test]
fn stop_reconnecting_ends_the_attempt_and_types_nothing() {
    use warpui::App;

    use super::super::session_toolbar::SshSessionToolbarAction;
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    // With the attempt's ssh running, and with its command line not submitted yet.
    for started in [true, false] {
        App::test((), |mut app| async move {
            let terminal = terminal_with_open_session(&mut app);
            let written = record_pty_writes(&mut app, &terminal);
            let id = terminal.id();
            SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
                begin_attempt(sessions, id, started, ctx)
            });

            press_in_toolbar(
                &mut app,
                &terminal,
                SshSessionToolbarAction::StopReconnecting,
            );

            SshSessions::handle(&app).read(&app, |sessions, _| {
                let session = sessions.session(id).expect("the session");
                assert_eq!(session.retry(), None);
                assert!(session.session.disconnected_by_hand());
            });
            assert!(written.borrow().is_empty());
            let window_id = app.read(|ctx| terminal.window_id(ctx));
            app.read(|ctx| assert!(ctx.check_view_or_child_focused(window_id, &id)));
        })
    }
}

#[test]
fn ctrl_c_goes_to_an_attempt_that_runs_and_stops_a_wait() {
    use warpui::App;

    use super::super::session_toolbar::SshSessionToolbarAction;
    use super::super::test_support::{record_pty_writes, terminal_with_open_session};

    for runs in [true, false] {
        App::test((), |mut app| async move {
            let terminal = terminal_with_open_session(&mut app);
            let written = record_pty_writes(&mut app, &terminal);
            let id = terminal.id();
            SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
                if runs {
                    begin_attempt(sessions, id, true, ctx);
                } else {
                    let tracked = sessions.sessions.get_mut(&id).expect("the session");
                    let effects = tracked.session.ssh_exited(Some(255));
                    sessions.apply(id, effects, ctx);
                }
            });

            // The key as the toolbar passes it on when it was drawn during the wait.
            press_in_toolbar(
                &mut app,
                &terminal,
                SshSessionToolbarAction::InterruptPressed,
            );

            // Never both: the key is typed, or the wait is stopped.
            SshSessions::handle(&app).read(&app, |sessions, _| {
                let session = sessions.session(id).expect("the session");
                assert!(!session.session.disconnected_by_hand());
                assert_eq!(session.retry(), runs.then_some(1));
            });
            let expected: &[Vec<u8>] = if runs { &[vec![3]] } else { &[] };
            assert_eq!(*written.borrow(), expected);
        })
    }
}

#[test]
fn a_zmx_session_its_client_reports_leaving_is_forgotten_at_once() {
    use warpui::App;

    use super::super::test_support::terminal_with_open_session;

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let id = terminal.id();
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            sessions.show_in_zmx_for_test(id, "dev", ctx);
            assert_eq!(
                sessions
                    .session(id)
                    .and_then(|session| session.zmx_session()),
                Some("dev")
            );

            sessions.on_terminal_event(&terminal, &TerminalEvent::ZmxSessionLeft, ctx);

            assert_eq!(
                sessions
                    .session(id)
                    .and_then(|session| session.zmx_session()),
                None
            );
        });
    })
}

#[test]
fn a_tab_whose_command_names_no_user_shows_who_ssh_logs_in_as() {
    use warpui::App;

    use super::super::test_support::terminal_with_open_session;

    // Read in place of the user's own configuration.
    let config = tempfile::NamedTempFile::new().expect("a configuration");
    std::fs::write(
        config.path(),
        "Host box\n  HostName 192.0.2.7\n  Port 2222\n  User deploy\n",
    )
    .expect("the configuration is written");
    let tokens = ["ssh", "-F", &config.path().display().to_string(), "box"].map(str::to_string);
    let profile = parse_typed_ssh(&shell_words::join(&tokens), &tokens)
        .expect("a typed ssh")
        .profile();

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let id = terminal.id();
        let connection = SshSessions::handle(&app).update(&mut app, |_, ctx| {
            prepare_connection(&profile, None, ctx)
                .expect("a connection")
                .0
        });
        assert_eq!(connection.address(), "box:22", "the user is not known yet");

        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            sessions.track(&terminal, connection, None, true, ctx);
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let address = SshSessions::handle(&app).read(&app, |sessions, _| {
                sessions
                    .session(id)
                    .expect("the session")
                    .connection()
                    .address()
            });
            if address == "deploy@192.0.2.7:2222" {
                break;
            }
            assert!(Instant::now() < deadline, "still {address}");
            Timer::after(Duration::from_millis(50)).await;
        }
    })
}

/// Has the session in `terminal` be an open one of a host left to ssh's configuration, whose
/// command names no control socket and forwards `forwards` by itself, and tells where the
/// toolbar's own connection for it would listen. Nothing answers at the host.
fn open_without_a_socket(
    app: &mut warpui::App,
    terminal: &ViewHandle<TerminalView>,
    forwards: Vec<ForwardedPort>,
) -> String {
    let tokens = ["ssh", "-F", "/dev/null", "-p", "1", "127.0.0.1"].map(str::to_string);
    let profile = parse_typed_ssh(&tokens.join(" "), &tokens)
        .expect("a typed ssh")
        .profile();
    let connection = SshSessions::handle(app).update(app, |_, ctx| {
        let (connection, _) = prepare_connection(&profile, None, ctx).expect("a connection");
        SshConnection {
            forwards,
            ..connection
        }
    });
    let socket = connection.control_path.clone();
    assert!(!connection.line.contains(&socket), "{}", connection.line);
    terminal.update(app, |view, _| {
        view.set_ssh_profile_launch(SshProfileLaunch::new(
            &profile,
            None,
            connection.line.clone(),
        ));
    });
    SshSessions::handle(app).update(app, |sessions, ctx| {
        sessions.show_open_for_test(terminal, connection, ctx);
    });
    socket
}

fn local_forward(port: u16) -> ForwardedPort {
    ForwardedPort {
        kind: zap_ng_ssh_manager::profiles::ForwardType::Local,
        host: "127.0.0.1".into(),
        port,
        target_address: "127.0.0.1".into(),
        target_port: 80,
        description: String::new(),
    }
}

#[test]
fn a_tab_that_names_no_socket_has_a_connection_made_for_its_toolbar() {
    use warpui::App;

    use super::super::test_support::terminal_with_open_session;

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let id = terminal.id();
        let own = open_without_a_socket(&mut app, &terminal, Vec::new());
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            for _ in 0..2 {
                let route = sessions.command_route(id, ctx);
                let Some(ZmxRoute::Master { socket, args, .. }) = route else {
                    panic!("went by {route:?}");
                };
                assert_eq!(socket, own);
                // Made as the tab's own ssh was.
                let of_tab = ["-F", "/dev/null", "-p", "1", "127.0.0.1"];
                assert!(args.ends_with(&of_tab.map(str::to_string)), "{args:?}");
            }
        });
    })
}

/// Listens at `path` as a shared connection of ssh's does, and answers `ssh -O check`, as
/// long as the test runs.
fn live_connection(path: &std::path::Path) {
    use std::io::{Read, Write};

    // ssh's PROTOCOL.mux: each message is its length and then its numbers.
    fn send(stream: &mut impl Write, numbers: &[u32]) -> std::io::Result<()> {
        let length = u32::try_from(numbers.len() * 4).expect("a short message");
        let words = std::iter::once(&length).chain(numbers);
        stream.write_all(
            &words
                .flat_map(|word| word.to_be_bytes())
                .collect::<Vec<_>>(),
        )
    }
    fn receive(stream: &mut impl Read) -> std::io::Result<Vec<u8>> {
        let mut length = [0; 4];
        stream.read_exact(&mut length)?;
        let mut message = vec![0; u32::from_be_bytes(length) as usize];
        stream.read_exact(&mut message)?;
        Ok(message)
    }
    const HELLO: u32 = 1;
    const VERSION: u32 = 4;
    const ALIVE: u32 = 0x8000_0005;

    let listener = std::os::unix::net::UnixListener::bind(path).expect("a control socket");
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = send(&mut stream, &[HELLO, VERSION])
                .and_then(|()| receive(&mut stream))
                .and_then(|_| receive(&mut stream))
                .and_then(|check| {
                    let request = check[4..8].try_into().expect("the request's number");
                    let request = u32::from_be_bytes(request);
                    send(&mut stream, &[ALIVE, request, std::process::id()])
                });
        }
    });
}

#[test]
fn the_connection_ssh_shares_by_its_configuration_is_found_while_it_is_live() {
    let directory = tempfile::tempdir().expect("a directory");
    let (config, socket) = (directory.path().join("config"), directory.path().join("cm"));
    std::fs::write(
        &config,
        format!(
            "Host shares\n  ControlPath {}\nHost box\n  HostName 192.0.2.7\n",
            socket.display()
        ),
    )
    .expect("the configuration is written");
    let found = |host: &str| {
        let args = ["-F", &config.display().to_string(), host].map(str::to_string);
        shared_socket(None, &args)
    };
    assert_eq!(found("shares"), None, "nothing listens there");
    live_connection(&socket);
    assert_eq!(found("shares"), Some(socket.display().to_string()));
    assert_eq!(found("box"), None);
}

#[test]
fn the_toolbars_connection_does_not_stand_for_the_login_of_the_tabs_ssh() {
    use warpui::App;

    use super::super::test_support::terminal_with_open_session;

    for (owner, state) in [
        (SocketOwner::Toolbar, SessionState::Connecting),
        (SocketOwner::Tab, SessionState::Open),
    ] {
        App::test((), |mut app| async move {
            let terminal = terminal_with_open_session(&mut app);
            let id = terminal.id();
            open_without_a_socket(&mut app, &terminal, Vec::new());
            let directory = tempfile::tempdir().expect("a directory");
            let socket = directory.path().join("cm");
            live_connection(&socket);
            SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
                let tracked = sessions.sessions.get_mut(&id).expect("the session");
                tracked.session.restart();
                assert!(tracked.session.command_started().is_empty());
                tracked.connection.control_path = socket.display().to_string();
                tracked.socket_owner = owner;
                let attempt = tracked.attempt;
                sessions.poll_open(id, attempt, ctx);
            });
            Timer::after(OPEN_POLL * 3).await;
            SshSessions::handle(&app).read(&app, |sessions, _| {
                let session = sessions.session(id).expect("the session");
                assert_eq!(session.state(), state, "a socket of {owner:?}");
            });
        })
    }
}

#[test]
fn a_connection_of_the_users_is_used_while_it_is_there_and_left_as_it_was() {
    use warpui::App;

    use super::super::test_support::terminal_with_open_session;

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let id = terminal.id();
        let configured = local_forward(8080);
        let own = open_without_a_socket(&mut app, &terminal, vec![configured.clone()]);
        let users = tempfile::NamedTempFile::new().expect("a stand-in for the socket");
        let path = users.path().display().to_string();
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            sessions.use_socket(id, path.clone(), ctx);
            assert_eq!(
                sessions.command_route(id, ctx),
                Some(ZmxRoute::Socket(path.clone()))
            );
            let session = sessions.session(id).expect("the session");
            assert_eq!(session.socket_owner, SocketOwner::User);
            // What names the tab's host stays, so that its zmx list does.
            assert_eq!(session.connection_key(), own);
            // The configuration's own port is on that connection, and can be stopped there.
            assert_eq!(sessions.forwards(id), std::slice::from_ref(&configured));
            assert!(session.can_stop_forward(&configured));

            // A port added there is taken off it when the tab's ssh ends.
            let mut added = Forwards::default();
            added.add(local_forward(9090));
            sessions.added_to_users.insert(path.clone(), added);
            let tracked = sessions.sessions.get_mut(&id).expect("the session");
            tracked.session.ssh_exited(Some(255));
            sessions.leave_users_connection(id, ctx);
            assert!(sessions.added_to_users.is_empty());
            let session = sessions.session(id).expect("the session");
            assert_eq!(session.socket_owner, SocketOwner::Toolbar);
            assert_eq!(session.connection().control_path, own);
        });

        // Gone while the tab's ssh runs on: the toolbar makes its own.
        let own = open_without_a_socket(&mut app, &terminal, Vec::new());
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            sessions.use_socket(id, path.clone(), ctx);
        });
        drop(users);
        SshSessions::handle(&app).update(&mut app, |sessions, ctx| {
            let route = sessions.command_route(id, ctx);
            assert!(
                matches!(&route, Some(ZmxRoute::Master { socket, .. }) if *socket == own),
                "{route:?}"
            );
            // Once its own was asked for, no other takes its place.
            assert!(!sessions.sessions[&id].may_take_shared_socket());
        });
    })
}

#[test]
fn a_port_the_tabs_ssh_forwards_by_itself_is_listed_and_cannot_be_stopped() {
    use warpui::App;

    use super::super::test_support::terminal_with_open_session;

    App::test((), |mut app| async move {
        let terminal = terminal_with_open_session(&mut app);
        let id = terminal.id();
        let (configured, added) = (local_forward(8080), local_forward(9090));
        let own = open_without_a_socket(&mut app, &terminal, vec![configured.clone()]);
        SshSessions::handle(&app).update(&mut app, |sessions, _| {
            assert_eq!(sessions.forwards(id), std::slice::from_ref(&configured));
            let session = sessions.session(id).expect("the session");
            assert!(!session.can_stop_forward(&configured));
            assert!(session.can_stop_forward(&added));
            // Over the socket the command itself names, every one can be stopped.
            let tracked = sessions.sessions.get_mut(&id).expect("the session");
            tracked.socket_owner = SocketOwner::Tab;
            assert!(tracked.can_stop_forward(&configured));
            assert_eq!(tracked.connection.control_path, own);
        });
    })
}

#[test]
fn a_socket_of_the_warpify_wrapper_is_told_from_one_of_the_users() {
    let directory = warp_terminal::local_tty::shell::ssh_socket_dir();
    assert!(is_of_wrapper(&format!("{directory}/1766580000123")));
    for path in ["cm-0a1b2c", "zap-ng-1", ""] {
        assert!(!is_of_wrapper(&format!("{directory}/{path}")), "{path}");
    }
    assert!(!is_of_wrapper("/tmp/1766580000123"));
}
