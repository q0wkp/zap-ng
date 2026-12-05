// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps that follow an `ssh` typed into the terminal's local shell: it connects to an
//! sshd the test runs on this computer, as the user running the test, on a port of its own,
//! with keys made for the test. Nothing of the user's ssh configuration is read or changed.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use warpui::integration::TestStep;
use warpui::{async_assert, App, SingletonEntity, WindowId};
use zap_ng_ssh_manager::profiles::{ForwardType, ForwardedPort, SessionState};

use super::step::{first_view, press, shot, toolbar, type_text};
use crate::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab;
use crate::ssh_profiles::session_toolbar::SshSessionToolbarAction;
use crate::ssh_profiles::zmx_sessions::ZmxListing;
use crate::ssh_profiles::{SshSessionToolbar, SshSessions, ZmxSessions};
use crate::terminal::TerminalView;

/// Where the test's sshd keeps its keys and configuration, and the port it listens on.
struct LocalSshd {
    directory: PathBuf,
    port: u16,
}

static LOCAL_SSHD: OnceLock<LocalSshd> = OnceLock::new();

const SSHD: &str = "/usr/sbin/sshd";

/// A port nothing listens on now.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .expect("a free port")
}

fn keygen(path: &Path) {
    let status = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "zap-ng-test", "-f"])
        .arg(path)
        .stdin(Stdio::null())
        .status()
        .expect("ssh-keygen runs");
    assert!(status.success(), "ssh-keygen made {}", path.display());
}

/// Starts an sshd in `directory` that lets in the user running the test with a key made for
/// it, on 127.0.0.1 alone. It runs before the test's steps are made, since they name its
/// port and key.
pub fn start_local_sshd(directory: &Path) {
    let directory = directory.to_path_buf();
    std::fs::create_dir_all(&directory).expect("the sshd's directory can be made");
    keygen(&directory.join("host"));
    keygen(&directory.join("client"));
    std::fs::copy(
        directory.join("client.pub"),
        directory.join("authorized_keys"),
    )
    .expect("the client's key can be authorized");
    let port = free_port();
    let config = format!(
        "Port {port}\nListenAddress 127.0.0.1\nHostKey {dir}/host\n\
         AuthorizedKeysFile {dir}/authorized_keys\nPidFile {dir}/sshd.pid\nUsePAM no\n\
         StrictModes no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n",
        dir = directory.display()
    );
    std::fs::write(directory.join("sshd_config"), config).expect("the sshd's configuration");
    // Without -D, sshd goes into the background once it listens.
    let status = Command::new(SSHD)
        .arg("-f")
        .arg(directory.join("sshd_config"))
        .arg("-E")
        .arg(directory.join("sshd.log"))
        .stdin(Stdio::null())
        .status()
        .expect("sshd runs");
    assert!(status.success(), "sshd started");
    let _ = LOCAL_SSHD.set(LocalSshd { directory, port });
}

/// Stops the sshd [`start_local_sshd`] started, and removes its directory.
pub fn stop_local_sshd() {
    let Some(sshd) = LOCAL_SSHD.get() else {
        return;
    };
    if let Ok(pid) = std::fs::read_to_string(sshd.directory.join("sshd.pid")) {
        let _ = Command::new("kill")
            .arg(pid.trim())
            .stdin(Stdio::null())
            .status();
    }
    let _ = std::fs::remove_dir_all(&sshd.directory);
}

/// Whether this computer has an sshd the test can start.
pub fn can_start_local_sshd() -> bool {
    Path::new(SSHD).is_file()
}

/// The `ssh` the user types: to the test's sshd, with its key and none of the user's
/// configuration.
fn typed_command() -> String {
    let sshd = LOCAL_SSHD.get().expect("the test's sshd runs");
    format!(
        "ssh -F /dev/null -i {} -p {} -o StrictHostKeyChecking=no \
         -o UserKnownHostsFile=/dev/null 127.0.0.1",
        sshd.directory.join("client").display(),
        sshd.port
    )
}

/// The session of the first terminal, as `read` sees it.
fn with_session<T>(
    app: &mut App,
    window_id: WindowId,
    read: impl FnOnce(Option<&crate::ssh_profiles::session::TrackedSession>) -> T,
) -> T {
    let terminal = first_view::<TerminalView>(app, window_id);
    app.read(|ctx| {
        let session = terminal.and_then(|terminal| SshSessions::as_ref(ctx).session(terminal.id()));
        read(session)
    })
}

/// The socket of the toolbar's own connection to the host of the typed session.
fn master_socket(app: &mut App, window_id: WindowId) -> Option<PathBuf> {
    with_session(app, window_id, |session| {
        session.map(|session| PathBuf::from(&session.connection().control_path))
    })
}

/// Prints the lines of the app's log about ssh, and the test sshd's log, when a step times out:
/// the test's directory, which holds them, is removed afterwards.
fn print_logs(_: &mut App, _: WindowId) -> warpui::integration::AssertionOutcome {
    if let Ok(path) = warp_logging::log_file_path() {
        let log = std::fs::read_to_string(&path).unwrap_or_default();
        eprintln!("--- the app's log about ssh ({}):", path.display());
        for line in log
            .lines()
            .filter(|line| line.to_lowercase().contains("ssh"))
        {
            eprintln!("{line}");
        }
    }
    if let Some(sshd) = LOCAL_SSHD.get() {
        let log = std::fs::read_to_string(sshd.directory.join("sshd.log")).unwrap_or_default();
        eprintln!("--- the test sshd's log:\n{log}");
    }
    // The step still fails: this only says why.
    warpui::integration::AssertionOutcome::failure("the step timed out".to_string())
}

/// The forward the test adds: a local port to the sshd itself.
fn test_forward() -> ForwardedPort {
    let sshd = LOCAL_SSHD.get().expect("the test's sshd runs");
    ForwardedPort {
        kind: ForwardType::Local,
        host: "127.0.0.1".to_string(),
        port: free_port(),
        target_address: "127.0.0.1".to_string(),
        target_port: sshd.port,
        description: String::new(),
    }
}

/// Types the `ssh` into the local shell and follows it: the toolbar appears and shows the
/// session open; its zmx list and a forwarded port go over a connection of its own, which
/// it makes; and once the remote shell exits, the toolbar and that connection are gone.
pub fn typed_ssh_steps(tag: &str) -> Vec<TestStep> {
    let forward = test_forward();
    let added = forward.clone();
    vec![
        // The local shell has to be ready: before, the line goes nowhere.
        wait_until_bootstrapped_single_pane_for_tab(0),
        TestStep::new("Type the ssh")
            .with_input_string(&typed_command(), None)
            .set_post_step_pause(Duration::from_millis(300)),
        press(&["enter"]),
        TestStep::new("Wait for the typed session to open")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the toolbar follows the typed ssh", |app, window_id| {
                let seen = with_session(app, window_id, |session| {
                    session.map(|session| (session.is_typed(), session.state()))
                });
                async_assert!(
                    seen == Some((true, SessionState::Open)),
                    "Expected the typed ssh to be followed and open, found {seen:?}"
                )
            })
            .add_named_assertion("the toolbar is there", |app, window_id| {
                async_assert!(
                    first_view::<SshSessionToolbar>(app, window_id).is_some(),
                    "Expected the terminal to have the session toolbar"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "typed-01-toolbar-open"),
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
            .add_named_assertion("the toolbar's connection listens", |app, window_id| {
                let socket = master_socket(app, window_id);
                async_assert!(
                    socket.as_ref().is_some_and(|socket| socket.exists()),
                    "Expected the toolbar's own connection at {socket:?}"
                )
            })
            .set_post_step_pause(Duration::from_millis(500)),
        shot(tag, "typed-02-zmx"),
        toolbar("Close the zmx sessions", SshSessionToolbarAction::CloseZmx),
        TestStep::new("Forward a port")
            .with_action(move |app, window_id, _| {
                let Some(terminal) = first_view::<TerminalView>(app, window_id) else {
                    return;
                };
                let forward = forward.clone();
                let sessions = app.read(|ctx| SshSessions::handle(ctx));
                sessions.update(app, |sessions, ctx| {
                    sessions.add_forward(terminal.id(), forward, ctx);
                });
            })
            .set_post_step_pause(Duration::from_millis(300)),
        TestStep::new("Wait for the port to be forwarded")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the forward is listed", move |app, window_id| {
                let terminal = first_view::<TerminalView>(app, window_id);
                let listed = app.read(|ctx| {
                    terminal.is_some_and(|terminal| {
                        SshSessions::as_ref(ctx)
                            .forwards(terminal.id())
                            .contains(&added)
                    })
                });
                async_assert!(listed, "Expected the forward over the toolbar's connection")
            }),
        toolbar("Open the ports", SshSessionToolbarAction::TogglePorts),
        shot(tag, "typed-03-ports"),
        toolbar("Close the ports", SshSessionToolbarAction::ClosePorts),
        type_text("exit"),
        press(&["enter"]),
        TestStep::new("Wait for the typed session to end")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session is no longer followed", |app, window_id| {
                let followed = with_session(app, window_id, |session| session.is_some());
                async_assert!(!followed, "Expected the ended typed ssh to be let go")
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "typed-04-ended"),
    ]
}
