// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps that open a tab for a host of an ssh configuration, whose command leaves
//! everything to ssh and names no control socket, and use the buttons of its toolbar. The
//! configuration is the test's own, beside the sshd it leads to.

use std::cell::RefCell;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use warpui::integration::TestStep;
use warpui::{App, SingletonEntity, ViewHandle, WindowId, async_assert};
use zap_ng_ssh_manager::profiles::{
    ForwardType, ForwardedPort, ProfilesDocument, SessionState, parse_typed_ssh,
};

use super::step::{first_view, shot, toolbar};
use super::typed::{
    drop_connections, free_port, print_logs, sshd_directory, sshd_port, wait_for_retry,
    wait_reconnected, with_session,
};
use crate::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab;
use crate::integration_testing::view_getters::workspace_view;
use crate::sftp_manager::SftpBrowserView;
use crate::ssh_profiles::session_toolbar::SshSessionToolbarAction;
use crate::ssh_profiles::test_support::MemorySecretStore;
use crate::ssh_profiles::zmx_sessions::ZmxListing;
use crate::ssh_profiles::{SshProfiles, SshSessionToolbar, SshSessions, ZmxSessions};
use crate::terminal::TerminalView;
use crate::workspace::WorkspaceAction;

/// By what the tab's ssh shares its connection, so that the toolbar makes none.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SharedBy {
    Nothing,
    /// `ControlMaster` in the ssh configuration.
    Configuration,
    /// The wrapper of a Warpified shell.
    Warpify,
}

/// A port of this computer that leads to the test's sshd.
fn forward_to_sshd() -> ForwardedPort {
    ForwardedPort {
        kind: ForwardType::Local,
        host: "127.0.0.1".to_owned(),
        port: free_port(),
        target_address: "127.0.0.1".to_owned(),
        target_port: sshd_port(),
        description: String::new(),
    }
}

/// Writes the configuration of the host `box`: the test's sshd, naming no user, and with
/// `forward` made by every ssh to it, which fails where the port is taken.
fn write_configuration(forward: &ForwardedPort, shared_by: SharedBy) -> PathBuf {
    let directory = sshd_directory();
    let path = directory.join("ssh_config");
    let mut configuration = format!(
        "Host box\n  HostName 127.0.0.1\n  Port {}\n  IdentityFile {}\n  IdentitiesOnly yes\n  \
         StrictHostKeyChecking no\n  UserKnownHostsFile /dev/null\n  \
         LocalForward 127.0.0.1:{} 127.0.0.1:{}\n  ExitOnForwardFailure yes\n",
        sshd_port(),
        directory.join("client").display(),
        forward.port,
        forward.target_port,
    );
    if shared_by == SharedBy::Configuration {
        let socket = directory.join("cm");
        configuration.push_str(&format!(
            "  ControlMaster auto\n  ControlPath {}\n",
            socket.display()
        ));
    }
    std::fs::write(&path, configuration).expect("the test's ssh configuration is written");
    path
}

/// The terminal with the session.
fn session_terminal(app: &mut App, window_id: WindowId) -> Option<ViewHandle<TerminalView>> {
    let terminals = app
        .views_of_type::<TerminalView>(window_id)
        .unwrap_or_default();
    app.read(|ctx| {
        let sessions = SshSessions::as_ref(ctx);
        terminals
            .into_iter()
            .find(|terminal| sessions.session(terminal.id()).is_some())
    })
}

/// Where the toolbar's own connection for the session listens.
fn toolbar_socket(app: &mut App, window_id: WindowId) -> Option<PathBuf> {
    with_session(app, window_id, |session| {
        session.map(|session| PathBuf::from(session.connection_key()))
    })
}

/// Whether the sshd answers at `forward`.
fn leads_to_sshd(forward: &ForwardedPort) -> bool {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, forward.port));
    let wait = Duration::from_secs(2);
    let mut banner = [0; 4];
    TcpStream::connect_timeout(&address, wait).is_ok_and(|mut stream| {
        stream.set_read_timeout(Some(wait)).is_ok()
            && stream.read_exact(&mut banner).is_ok()
            && &banner == b"SSH-"
    })
}

/// Opens the zmx list and waits until the host has answered: over the connection of the
/// tab's ssh where it is `shared`, and otherwise over one of the toolbar's own.
fn list_zmx(shared: bool) -> Vec<TestStep> {
    vec![
        toolbar("Open the zmx sessions", SshSessionToolbarAction::ToggleZmx),
        TestStep::new("Wait for the host's zmx sessions")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the listing reached the host", |app, window_id| {
                let toolbar = first_view::<SshSessionToolbar>(app, window_id);
                let listing = app.read(|ctx| {
                    let host = toolbar?.as_ref(ctx).zmx_host_for_test(ctx)?;
                    let state = ZmxSessions::as_ref(ctx).state(&host)?;
                    (!state.refreshing).then(|| state.listing.clone())
                });
                // The host may have no zmx: that it said so shows the command reached it.
                let reached = match &listing {
                    Some(ZmxListing::Loaded(_)) => true,
                    Some(ZmxListing::Failed(error)) => {
                        *error == crate::t!("ssh-profiles-zmx-not-installed")
                    }
                    _ => false,
                };
                async_assert!(
                    reached,
                    "Expected the zmx listing to reach the host: {listing:?}"
                )
            })
            .add_named_assertion("it went the right way", move |app, window_id| {
                let socket = toolbar_socket(app, window_id);
                async_assert!(
                    socket
                        .as_ref()
                        .is_some_and(|socket| socket.exists() != shared),
                    "Expected a connection of the toolbar's own at {socket:?}: {}",
                    !shared
                )
            })
            .set_post_step_pause(Duration::from_millis(500)),
    ]
}

/// Has the session forward `forward`, or with `stop` no longer, and waits for it.
fn change_forward(forward: &ForwardedPort, stop: bool) -> Vec<TestStep> {
    let name = if stop { "Stop" } else { "Add" };
    let (asked, awaited) = (forward.clone(), forward.clone());
    vec![
        TestStep::new(&format!("{name} a forward")).with_action(move |app, window_id, _| {
            let terminal = session_terminal(app, window_id).expect("the session's terminal");
            let forward = asked.clone();
            let sessions = app.read(SshSessions::handle);
            sessions.update(app, |sessions, ctx| {
                if stop {
                    sessions.remove_forward(terminal.id(), forward, ctx);
                } else {
                    sessions.add_forward(terminal.id(), forward, ctx);
                }
            });
        }),
        TestStep::new(&format!("{name} a forward: wait for it"))
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the list and the port agree", move |app, window_id| {
                let terminal = session_terminal(app, window_id);
                let listed = app.read(|ctx| {
                    terminal.is_some_and(|terminal| {
                        SshSessions::as_ref(ctx)
                            .forwards(terminal.id())
                            .contains(&awaited)
                    })
                });
                let open = leads_to_sshd(&awaited);
                async_assert!(
                    listed != stop && open != stop,
                    "Expected the forward's end to be {stop}: listed {listed}, open {open}"
                )
            })
            .set_post_step_pause(Duration::from_millis(500)),
    ]
}

/// A tab for a host of the ssh configuration shows who ssh logs in as; its zmx list, its
/// ports and SFTP work, over a connection the toolbar makes when first needed; after the
/// connection was lost they work again; and once the remote shell exits, the toolbar's
/// connections are gone. Where the tab's ssh shares its connection, the toolbar makes none.
pub fn configured_host_steps(tag: &str, shared_by: SharedBy) -> Vec<TestStep> {
    let name = match shared_by {
        SharedBy::Nothing => "configured",
        SharedBy::Configuration => "configured-shared",
        SharedBy::Warpify => "configured-warpify",
    };
    let shared = shared_by != SharedBy::Nothing;
    let of_configuration = forward_to_sshd();
    let configuration = write_configuration(&of_configuration, shared_by);
    let tokens = ["ssh", "-F", &configuration.display().to_string(), "box"].map(str::to_owned);
    let profile = parse_typed_ssh(&tokens.join(" "), &tokens)
        .expect("an ssh to a host")
        .profile();
    let address = format!(
        "{}@127.0.0.1:{}",
        std::env::var("USER").expect("USER is set"),
        sshd_port()
    );

    let mut steps = vec![
        wait_until_bootstrapped_single_pane_for_tab(0),
        TestStep::new("Open a tab for the host").with_action(move |app, window_id, _| {
            let profiles = app.read(SshProfiles::handle);
            profiles.update(app, |profiles, ctx| {
                profiles.set_secret_store(Box::new(MemorySecretStore::default()));
                profiles.update(ctx, |document| *document = ProfilesDocument::default());
            });
            let workspace = workspace_view(app, window_id);
            app.dispatch_typed_action(
                window_id,
                &[workspace.id()],
                &WorkspaceAction::LaunchSshProfile {
                    profile: Box::new(profile.clone()),
                    note_recent: false,
                },
            );
        }),
        TestStep::new("Wait for the session to open")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("it is open as who ssh logs in as", move |app, window_id| {
                let seen = with_session(app, window_id, |session| {
                    session.map(|session| (session.state(), session.connection().address()))
                });
                async_assert!(
                    seen == Some((SessionState::Open, address.clone())),
                    "Expected an open session as {address}, found {seen:?}"
                )
            })
            .add_named_assertion(
                "no connection was made for the toolbar",
                |app, window_id| {
                    let socket = toolbar_socket(app, window_id);
                    async_assert!(
                        socket.as_ref().is_some_and(|socket| !socket.exists()),
                        "Expected nothing at {socket:?} before a button needs it"
                    )
                },
            )
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, &format!("{name}-01-open")),
    ];
    steps.extend(list_zmx(shared));
    steps.extend([
        shot(tag, &format!("{name}-02-zmx")),
        toolbar("Close the zmx sessions", SshSessionToolbarAction::CloseZmx),
    ]);
    let added = forward_to_sshd();
    steps.extend(change_forward(&added, false));
    steps.extend([
        toolbar("Open the ports", SshSessionToolbarAction::TogglePorts),
        shot(tag, &format!("{name}-03-ports")),
        toolbar("Close the ports", SshSessionToolbarAction::ClosePorts),
    ]);
    steps.extend(change_forward(&added, true));
    steps.extend([
        TestStep::new("Look at the port of the configuration")
            .add_named_assertion("it goes on", move |_, _| {
                async_assert!(leads_to_sshd(&of_configuration), "Expected it to go on")
            }),
        drop_connections(),
        wait_for_retry(1),
        wait_reconnected(),
    ]);
    steps.extend(list_zmx(shared));
    let socket = Rc::new(RefCell::new(None));
    let ending = socket.clone();
    steps.extend([
        shot(tag, &format!("{name}-04-zmx-reconnected")),
        toolbar("Close the zmx sessions", SshSessionToolbarAction::CloseZmx),
    ]);
    // SFTP goes over the connection the configuration shares, whose ssh would then wait for
    // SFTP to end before it ends itself.
    if shared_by != SharedBy::Configuration {
        steps.extend([
            toolbar("Open SFTP", SshSessionToolbarAction::OpenSftp),
            TestStep::new("Wait for SFTP to connect")
                .set_timeout(Duration::from_secs(30))
                .set_on_failure_handler("print the logs", print_logs)
                .add_named_assertion("SFTP connected", |app, window_id| {
                    let pane = first_view::<SftpBrowserView>(app, window_id);
                    let state = app.read(|ctx| {
                        pane.map(|pane| format!("{:?}", pane.as_ref(ctx).connection_state()))
                    });
                    async_assert!(
                        state.as_deref() == Some("Connected"),
                        "Expected SFTP to connect as the tab's ssh did, found {state:?}"
                    )
                })
                .set_post_step_pause(Duration::from_secs(1)),
            shot(tag, &format!("{name}-05-sftp")),
        ]);
    }
    steps.extend([
        TestStep::new("Exit the remote shell").with_action(move |app, window_id, _| {
            *ending.borrow_mut() = toolbar_socket(app, window_id);
            let terminal = session_terminal(app, window_id).expect("the session's terminal");
            terminal.update(app, |view, ctx| view.write_to_pty(b"exit\r".to_vec(), ctx));
        }),
        TestStep::new("Wait for the connections to end")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the toolbar's is gone", move |app, window_id| {
                let running = with_session(app, window_id, |session| {
                    session.is_some_and(|session| session.is_running())
                });
                // The tab, and its session with it, may be closed by now.
                let socket = socket.borrow();
                async_assert!(
                    !running && socket.as_ref().is_some_and(|socket| !socket.exists()),
                    "Expected ssh to end (runs: {running}) and nothing at {socket:?}"
                )
            }),
    ]);
    steps
}
