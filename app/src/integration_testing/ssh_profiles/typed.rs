// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps that follow an `ssh` typed into the terminal's local shell: it connects to an
//! sshd the test runs on this computer, as the user running the test, on a port of its own,
//! with keys made for the test. Nothing of the user's ssh configuration is read or changed.

use std::io::Write as _;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use command::blocking::Command;
use warp_core::SessionId;
use warpui::integration::TestStep;
use warpui::{App, SingletonEntity, TypedActionView, WindowId, async_assert};
use zap_ng_ssh_manager::profiles::{
    AuthMethod, ForwardType, ForwardedPort, Profile, ProfileSettings, ProfilesDocument,
    SessionState, SshPrompt, TreeRowId, TypedKind,
};

use super::disconnect::stop_during_attempt_steps;
use super::network::{network_down, network_port, network_up};
use super::step::{
    first_view, open_settings_page, page, press, prompt, shot, toolbar, toolbar_on_listed_host,
    tree,
};
use crate::integration_testing::input::{input_contains_string, tab_completions_menu_is_open};
use crate::integration_testing::leftovers;
use crate::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab;
use crate::integration_testing::view_getters::{single_input_view_for_tab, workspace_view};
use crate::settings_view::ssh_profiles_page::SshProfilesPageAction;
use crate::sftp_manager::SftpBrowserView;
use crate::ssh_profiles::prompt_view::SshPromptAction;
use crate::ssh_profiles::session_toolbar::SshSessionToolbarAction;
use crate::ssh_profiles::test_support::MemorySecretStore;
use crate::ssh_profiles::tree_view::SshProfileTreeAction;
use crate::ssh_profiles::zmx_sessions::ZmxListing;
use crate::ssh_profiles::{
    SshProfiles, SshPromptView, SshSessionToolbar, SshSessions, ZmxSessions,
};
use crate::terminal::model::block::TranscriptScope;
use crate::terminal::model::session::SessionType;
use crate::terminal::model::session::command_executor::remote_server_executor::RemoteServerCommandExecutor;
use crate::terminal::view::TerminalAction;
use crate::terminal::warpify::settings::WarpifySettings;
use crate::terminal::{TerminalView, zmx};
use crate::workspace::WorkspaceAction;

/// Where the test's sshd keeps its keys and configuration, and the port it listens on.
struct LocalSshd {
    directory: PathBuf,
    port: u16,
}

static LOCAL_SSHD: OnceLock<LocalSshd> = OnceLock::new();

const SSHD: &str = "/usr/sbin/sshd";

/// The file in the sshd's directory that may hold configuration of a test's own.
pub(super) const HOST_OWN_CONFIG: &str = "sshd_config_of_test";

/// A port nothing listens on now.
pub(super) fn free_port() -> u16 {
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
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .expect("ssh-keygen runs");
    assert!(status.success(), "ssh-keygen made {}", path.display());
}

/// Writes, in `directory`, what makes the zsh of the test's host find `zmx` before any other,
/// such as one the user has installed, and returns the directory zsh is to read it from. Only
/// the `.zshenv` is the test's: the rest of the user's own startup files run as ever. It has to
/// be zsh that does it, since a PATH handed to the shell is made anew by those files.
///
/// With `slow_start`, the shells of zmx sessions take that long to start. zsh then reads all
/// its startup files from the directory, also in the sessions, and those source the user's.
fn write_zsh_startup_file(directory: &Path, zmx: &Path, slow_start: Option<Duration>) -> PathBuf {
    let bin = zmx.parent().expect("zmx is in a directory");
    let zsh_directory = directory.join("zsh");
    std::fs::create_dir_all(&zsh_directory).expect("the directory of zsh's startup file");
    let from_here = if let Some(slow_start) = slow_start {
        for file in [".zprofile", ".zshrc", ".zlogin"] {
            let sleep = if file == ".zshrc" {
                format!("[[ -n $ZMX_SESSION ]] && sleep {}\n", slow_start.as_secs())
            } else {
                String::new()
            };
            let startup = format!("{sleep}[[ -r ~/{file} ]] && source ~/{file}\n");
            std::fs::write(zsh_directory.join(file), startup).expect("zsh's startup file");
        }
        ""
    } else {
        "unset ZDOTDIR"
    };
    let startup = format!(
        r#"{from_here}
[[ -r ~/.zshenv ]] && source ~/.zshenv
path=({bin} $path)
# The files an interactive shell reads after this one may put others first again.
if [[ -o interactive ]]; then
  _zap_ng_test_zmx_first() {{
    path=({bin} $path)
    precmd_functions=(${{precmd_functions:#_zap_ng_test_zmx_first}})
    unfunction _zap_ng_test_zmx_first
  }}
  precmd_functions+=(_zap_ng_test_zmx_first)
fi
"#,
        bin = shell_words::quote(&bin.display().to_string())
    );
    std::fs::write(zsh_directory.join(".zshenv"), startup).expect("zsh's startup file");
    zsh_directory
}

/// Starts an sshd in `directory` that lets in the user running the test with a key made for
/// it, on 127.0.0.1 alone. It runs before the test's steps are made, since they name its
/// port and key. Its directory is recorded as the test run's: the sshd, and the zmx sessions
/// in the `zmx` there, are ended with the run, however that ends.
pub fn start_local_sshd(directory: &Path) {
    start_local_sshd_with(directory, None);
}

/// [`start_local_sshd`], on whose host the shell of a zmx session takes `slow_start` to start.
pub fn start_local_sshd_with_slow_zmx_shells(directory: &Path, slow_start: Duration) {
    start_local_sshd_with(directory, Some(slow_start));
}

fn start_local_sshd_with(directory: &Path, slow_start: Option<Duration>) {
    let directory = directory.to_path_buf();
    leftovers::make_directory(&directory).expect("the sshd's directory can be made");
    keygen(&directory.join("host"));
    keygen(&directory.join("client"));
    std::fs::copy(
        directory.join("client.pub"),
        directory.join("authorized_keys"),
    )
    .expect("the client's key can be authorized");
    let port = free_port();
    // ZMX_DIR reaches every session, so that the zmx commands ZapNG runs outside the terminal
    // find the test's zmx sessions as the shell in it does. sshd takes one SetEnv line alone.
    // SFTP is served by the sshd itself: systems keep the sftp-server program in various places.
    let zsh_directory = test_zmx()
        .map(|zmx| write_zsh_startup_file(&directory, &zmx, slow_start))
        .map(|zsh| format!(" ZDOTDIR={}", zsh.display()))
        .unwrap_or_default();
    // The first word on a subject counts: what a test's host has of its own comes first.
    let config = format!(
        "Include {dir}/{HOST_OWN_CONFIG}*\nPort {port}\nListenAddress 127.0.0.1\nHostKey {dir}/host\n\
         AuthorizedKeysFile {dir}/authorized_keys\nPidFile {dir}/sshd.pid\nUsePAM no\n\
         StrictModes no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n\
         Subsystem sftp internal-sftp\nSetEnv ZMX_DIR={dir}/zmx{zsh_directory}\n",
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
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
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
        // Its children serve the connections: ending them ends every ssh still connected,
        // the toolbar's own connection too, also when a failed test exits without the app's
        // quit hook running.
        let _ = Command::new("pkill")
            .args(["-P", pid.trim()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = Command::new("kill")
            .arg(pid.trim())
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status();
    }
    let _ = std::fs::remove_dir_all(&sshd.directory);
}

/// The directory of the test's sshd, removed after the test.
pub(super) fn sshd_directory() -> &'static Path {
    &LOCAL_SSHD.get().expect("the test's sshd runs").directory
}

/// The port the test's sshd listens on.
pub(super) fn sshd_port() -> u16 {
    LOCAL_SSHD.get().expect("the test's sshd runs").port
}

/// The file ssh keeps the host keys of the test's sshd in, when the test runs one.
pub fn test_known_hosts_file() -> Option<String> {
    let sshd = LOCAL_SSHD.get()?;
    Some(sshd.directory.join("known_hosts").display().to_string())
}

/// Whether this computer has an sshd the test can start.
pub fn can_start_local_sshd() -> bool {
    Path::new(SSHD).is_file()
}

/// The `ssh` the user types: to the test's sshd, with its key and none of the user's
/// configuration, with `extra` options before the destination and `after` it.
pub(super) fn typed_command(extra: &str, after: &str) -> String {
    let sshd = LOCAL_SSHD.get().expect("the test's sshd runs");
    format!(
        "ssh -F /dev/null -i {} -p {} -o StrictHostKeyChecking=no \
         -o UserKnownHostsFile=/dev/null {extra}127.0.0.1{after}",
        sshd.directory.join("client").display(),
        sshd.port
    )
}

/// The `ssh` the user types, through the test's network ([`network_port`]), with keepalives
/// every second and a connect timeout of two seconds, as a user would set them.
fn typed_command_over_network() -> String {
    let sshd = LOCAL_SSHD.get().expect("the test's sshd runs");
    format!(
        "ssh -F /dev/null -i {} -p {} -o StrictHostKeyChecking=no \
         -o UserKnownHostsFile=/dev/null -o ServerAliveInterval=1 -o ServerAliveCountMax=2 \
         -o ConnectTimeout=2 127.0.0.1",
        sshd.directory.join("client").display(),
        network_port(sshd.port)
    )
}

/// The session of the first terminal that has one, as `read` sees it.
pub(super) fn with_session<T>(
    app: &mut App,
    window_id: WindowId,
    read: impl FnOnce(Option<&crate::ssh_profiles::session::TrackedSession>) -> T,
) -> T {
    let terminals = app
        .views_of_type::<TerminalView>(window_id)
        .unwrap_or_default();
    app.read(|ctx| {
        let sessions = SshSessions::as_ref(ctx);
        let session = terminals
            .iter()
            .find_map(|terminal| sessions.session(terminal.id()));
        read(session)
    })
}

/// The socket of the toolbar's own connection to the host of the typed session.
fn master_socket(app: &mut App, window_id: WindowId) -> Option<PathBuf> {
    with_session(app, window_id, |session| {
        session.map(|session| PathBuf::from(&session.connection().control_path))
    })
}

/// Prints what each terminal of the window shows and what ZapNG knows of its ssh: the end of
/// the running command's output, the zmx session, and the line still to be typed after login.
fn print_terminals(app: &mut App, window_id: WindowId) {
    const LINES_PRINTED: usize = 30;

    let terminals = app
        .views_of_type::<TerminalView>(window_id)
        .unwrap_or_default();
    app.read(|ctx| {
        let sessions = SshSessions::as_ref(ctx);
        for terminal in &terminals {
            let id = terminal.id();
            match sessions.session(id) {
                Some(session) => eprintln!(
                    "--- terminal {id:?}: ssh {:?}, typed {:?}, retry {:?}, zmx session to get \
                     back to {:?}, still to be typed {:?}",
                    session.state(),
                    session.typed_kind(),
                    session.retry(),
                    session.zmx_session(),
                    session.untyped_after_login(),
                ),
                None => eprintln!("--- terminal {id:?}: no ssh is followed"),
            }
            let view = terminal.as_ref(ctx);
            // Before the model is locked: it locks the model itself.
            let running = view.is_long_running();
            let model = view.model.lock();
            let output = model
                .block_list()
                .active_block()
                .output_grid()
                .contents_to_string_with_secrets_unobfuscated(false, None);
            let lines: Vec<&str> = output.trim_end().lines().collect();
            eprintln!(
                "    a command runs: {running}, reported zmx session {:?}, the end of its output:",
                model.zmx_session(),
            );
            for line in &lines[lines.len().saturating_sub(LINES_PRINTED)..] {
                // Quoted, so that what a prompt ends in can be told.
                eprintln!("    {line:?}");
            }
        }
    });
}

/// Prints the terminals, the lines of the app's log about ssh, and the test sshd's log, when a
/// step times out: the test's directory, which holds the logs, is removed afterwards.
pub(super) fn print_logs(
    app: &mut App,
    window_id: WindowId,
) -> warpui::integration::AssertionOutcome {
    print_terminals(app, window_id);
    if let Ok(path) = warp_logging::log_file_path() {
        let log = std::fs::read_to_string(&path).unwrap_or_default();
        eprintln!(
            "--- the app's log about ssh and sessions ({}):",
            path.display()
        );
        for line in log.lines().filter(|line| {
            let line = line.to_lowercase();
            [
                "ssh",
                "executor",
                "in-band",
                "in band",
                "bootstrap",
                "zmx",
                "initshell",
                "remote",
                "[warn]",
                "[error]",
                "hook",
            ]
            .iter()
            .any(|word| line.contains(word))
        }) {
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

/// Types `line` into the local shell and waits until the toolbar follows the ssh it runs,
/// as open and of the kind `kind`.
pub(super) fn run_and_wait_open(line: String, kind: TypedKind) -> Vec<TestStep> {
    vec![
        // An SFTP pane opened before has the focus.
        TestStep::new("Focus the terminal").with_action(|app, window_id, _| {
            if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                terminal.update(app, |_, ctx| ctx.focus_self());
            }
        }),
        TestStep::new(&format!("Type '{line}'"))
            .with_input_string(&line, None)
            .set_post_step_pause(Duration::from_millis(300)),
        press(&["enter"]),
        wait_open(kind),
    ]
}

/// Waits until the toolbar follows the typed ssh as open and of the kind `kind`.
fn wait_open(kind: TypedKind) -> TestStep {
    TestStep::new("Wait for the typed session to open")
        .set_timeout(Duration::from_secs(30))
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("the toolbar follows the ssh", move |app, window_id| {
            let seen = with_session(app, window_id, |session| {
                session.map(|session| (session.typed_kind(), session.state()))
            });
            async_assert!(
                seen == Some((Some(kind), SessionState::Open)),
                "Expected the ssh to be followed as open, found {seen:?}"
            )
        })
        .add_named_assertion("the toolbar is there", |app, window_id| {
            async_assert!(
                first_view::<SshSessionToolbar>(app, window_id).is_some(),
                "Expected the terminal to have the session toolbar"
            )
        })
        .set_post_step_pause(Duration::from_secs(1))
}

/// Ends the remote shell or program with `exit_line` (or ssh itself, with Ctrl-C) and waits until the toolbar lets the
/// session go.
fn exit_and_wait_ended(exit_line: &'static str) -> Vec<TestStep> {
    vec![
        TestStep::new(&format!("Type '{exit_line}' in the remote shell"))
            .with_action(move |app, window_id, _| {
                // Ctrl-C is a key of its own, as the user presses it; a line ends with Enter.
                let keys = if exit_line == "\u{3}" {
                    exit_line.to_owned()
                } else {
                    format!("{exit_line}\r")
                };
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| view.write_to_pty(keys.into_bytes(), ctx));
                }
            })
            .set_post_step_pause(Duration::from_millis(300)),
        TestStep::new("Wait for the typed session to end")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session is no longer followed", |app, window_id| {
                let followed = with_session(app, window_id, |session| session.is_some());
                async_assert!(!followed, "Expected the ended ssh to be let go")
            })
            .set_post_step_pause(Duration::from_secs(1)),
    ]
}

/// Types the `ssh` into the local shell and follows it: the toolbar appears and shows the
/// session open; its zmx list and a forwarded port go over a connection of its own, which
/// it makes; SFTP connects with the ssh's options; and once the remote shell exits, the
/// toolbar and that connection are gone. Then the same for an ssh that is not the whole
/// command line, and for one that runs a remote program in a terminal.
pub fn typed_ssh_steps(tag: &str) -> Vec<TestStep> {
    let forward = test_forward();
    let added = forward.clone();
    let mut steps = vec![
        // The local shell has to be ready: before, the line goes nowhere.
        wait_until_bootstrapped_single_pane_for_tab(0),
    ];
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.extend([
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
                let sessions = app.read(SshSessions::handle);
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
        // The test's key, port and options reach the host only from the typed command.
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
                    "Expected SFTP to connect with the ssh's options, found {state:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "typed-04-sftp"),
    ]);
    steps.extend(exit_and_wait_ended("exit"));
    steps.push(shot(tag, "typed-05-ended"));
    // An ssh behind another command: found among the running processes.
    steps.extend(run_and_wait_open(
        format!("cd ~ && {}", typed_command("", "")),
        TypedKind::Shell,
    ));
    steps.push(shot(tag, "typed-06-chained-open"));
    steps.extend(exit_and_wait_ended("exit"));
    // A remote program in a terminal.
    steps.extend(run_and_wait_open(
        typed_command("-t ", " /bin/sh -i"),
        TypedKind::Command,
    ));
    steps.push(shot(tag, "typed-07-command-open"));
    steps.extend(exit_and_wait_ended("exit"));
    // A connection with no remote terminal: logged in once it runs without asking.
    steps.extend(run_and_wait_open(
        typed_command("-T ", ""),
        TypedKind::NoTerminal,
    ));
    steps.push(shot(tag, "typed-08-no-terminal-open"));
    steps.extend(exit_and_wait_ended("exit"));
    // Forwards only: no remote command at all, ended with Ctrl-C.
    steps.extend(run_and_wait_open(
        typed_command("-N ", ""),
        TypedKind::ForwardsOnly,
    ));
    steps.push(shot(tag, "typed-09-forwards-only-open"));
    steps.extend(exit_and_wait_ended("\u{3}"));
    steps
}

/// The passphrase of the key [`typed_command_that_asks`] uses.
const TEST_PASSPHRASE: &str = "zap-ng-test-passphrase";

/// The `ssh` the user types, with `extra` options, that asks before it logs in: whether to
/// trust the host, whose key it does not know, and the passphrase of its key.
fn typed_command_that_asks(extra: &str) -> String {
    let sshd = LOCAL_SSHD.get().expect("the test's sshd runs");
    let key = sshd.directory.join("client_with_passphrase");
    if !key.exists() {
        std::fs::copy(sshd.directory.join("client"), &key).expect("the client's key is copied");
        let status = Command::new("ssh-keygen")
            .args(["-q", "-p", "-P", "", "-N", TEST_PASSPHRASE, "-f"])
            .arg(&key)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .status()
            .expect("ssh-keygen runs");
        assert!(status.success(), "ssh-keygen gave the key a passphrase");
    }
    // The host's key is recorded nowhere, so each ssh asks about it anew.
    format!(
        "ssh -F /dev/null -i {} -p {} -o IdentitiesOnly=yes -o IdentityAgent=none \
         -o UserKnownHostsFile=/dev/null -o GlobalKnownHostsFile=/dev/null {extra}127.0.0.1",
        key.display(),
        sshd.port
    )
}

/// Waits until the running ssh asks what holds `question`, sees that it is not taken for
/// logged in while it waits, and types `answer`.
fn answer_in_terminal(question: &'static str, answer: &'static str) -> Vec<TestStep> {
    vec![
        TestStep::new(&format!("Wait for ssh to ask '{question}'"))
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the question is on the screen", move |app, window_id| {
                let terminal = first_view::<TerminalView>(app, window_id);
                let asked = app.read(|ctx| {
                    terminal.is_some_and(|terminal| {
                        terminal
                            .as_ref(ctx)
                            .model
                            .lock()
                            .block_list()
                            .active_block()
                            .output_grid()
                            .contents_to_string_with_secrets_unobfuscated(false, None)
                            .contains(question)
                    })
                });
                async_assert!(asked, "Expected ssh to ask '{question}'")
            })
            // Longer than an ssh that asks nothing runs before it is taken for logged in.
            .set_post_step_pause(Duration::from_secs(5)),
        TestStep::new("Answer the question")
            .add_named_assertion("the login still waits", |app, window_id| {
                let state = with_session(app, window_id, |session| {
                    session.map(|session| session.state())
                });
                async_assert!(
                    state == Some(SessionState::Connecting),
                    "Expected the ssh to be connecting while it asks, found {state:?}"
                )
            })
            .with_action(move |app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| {
                        view.write_to_pty(format!("{answer}\n").into_bytes(), ctx);
                    });
                }
            })
            .set_post_step_pause(Duration::from_millis(300)),
    ]
}

/// An `ssh` without a remote terminal (`-T`, `-N`) that asks before it logs in is followed as
/// connecting while a question waits, and as open once they are answered.
pub fn typed_ssh_that_asks_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    for (name, option, kind, exit_line) in [
        ("no-terminal", "-T ", TypedKind::NoTerminal, "exit"),
        ("forwards-only", "-N ", TypedKind::ForwardsOnly, "\u{3}"),
    ] {
        let line = typed_command_that_asks(option);
        steps.extend([
            TestStep::new(&format!("Type '{line}'"))
                .with_input_string(&line, None)
                .set_post_step_pause(Duration::from_millis(300)),
            press(&["enter"]),
        ]);
        steps.extend(answer_in_terminal("yes/no", "yes"));
        steps.extend(answer_in_terminal("Enter passphrase", TEST_PASSPHRASE));
        steps.push(wait_open(kind));
        steps.push(shot(tag, &format!("typed-asks-{name}-open")));
        steps.extend(exit_and_wait_ended(exit_line));
    }
    steps
}

/// Ends every connection the test's sshd serves, from its side, as a lost network would end
/// them for ssh: ssh says the connection was closed and exits with its own error status.
pub(super) fn drop_connections() -> TestStep {
    TestStep::new("Drop the connections on the sshd's side")
        .with_action(|_, _, _| {
            let sshd = LOCAL_SSHD.get().expect("the test's sshd runs");
            let pid = std::fs::read_to_string(sshd.directory.join("sshd.pid"))
                .expect("the sshd wrote its pid");
            // The sshd serves each connection in a process of its own, a child of the one
            // that listens.
            let status = Command::new("pkill")
                .args(["-P", pid.trim()])
                .stdin(Stdio::null())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .status()
                .expect("pkill runs");
            assert!(status.success(), "the sshd served a connection to drop");
        })
        .set_post_step_pause(Duration::from_millis(300))
}

/// Ends the test's sshd and every connection it serves: from then on each attempt to
/// connect is refused, and the waits between them grow.
pub(super) fn stop_sshd() -> TestStep {
    TestStep::new("Stop the sshd and drop its connections")
        .with_action(|_, _, _| {
            let sshd = LOCAL_SSHD.get().expect("the test's sshd runs");
            let pid = std::fs::read_to_string(sshd.directory.join("sshd.pid"))
                .expect("the sshd wrote its pid");
            // The connections first: the sshd serves each in a child of its own.
            for (program, args) in [
                ("pkill", vec!["-P", pid.trim()]),
                ("kill", vec![pid.trim()]),
            ] {
                let _ = Command::new(program)
                    .args(&args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit())
                    .status();
            }
        })
        .set_post_step_pause(Duration::from_millis(300))
}

/// Waits until the session of the first terminal waits for attempt `attempt` or a later one
/// to connect again after its connection was lost.
pub(super) fn wait_for_retry(attempt: u32) -> TestStep {
    TestStep::new(&format!(
        "Wait for attempt {attempt} to connect again by itself"
    ))
    .set_timeout(Duration::from_secs(30))
    .set_on_failure_handler("print the logs", print_logs)
    .add_named_assertion(
        "the session waits to connect again",
        move |app, window_id| {
            let seen = with_session(app, window_id, |session| {
                session.map(|session| (session.waits_for_retry(), session.retry()))
            });
            async_assert!(
                matches!(seen, Some((true, Some(waiting))) if waiting >= attempt),
                "Expected the lost connection to wait for attempt {attempt}, found {seen:?}"
            )
        },
    )
}

/// Waits until the session of the first terminal is open again, after `wait_for_retry`.
pub(super) fn wait_reconnected() -> TestStep {
    TestStep::new("Wait for the connection to open again")
        .set_timeout(Duration::from_secs(60))
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("the session is open again", |app, window_id| {
            let seen = with_session(app, window_id, |session| {
                session.map(|session| (session.state(), session.retry(), session.is_running()))
            });
            async_assert!(
                seen == Some((SessionState::Open, None, true)),
                "Expected the session to be open again, found {seen:?}"
            )
        })
        .set_post_step_pause(Duration::from_secs(1))
}

/// An `ssh` typed into the local shell whose connection is lost connects again by itself,
/// and is open again; lost once more, ctrl-c stops the attempts and the tab is its local
/// shell's again.
pub fn typed_reconnect_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.extend([
        drop_connections(),
        wait_for_retry(1),
        shot(tag, "typed-reconnect-01-waiting"),
        wait_reconnected(),
        shot(tag, "typed-reconnect-02-open-again"),
        // With the sshd gone the attempts fail, and the wait before the third is long
        // enough for a key.
        stop_sshd(),
        wait_for_retry(3),
        press(&["ctrl-c"]),
        TestStep::new("Wait for the attempts to stop")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session is no longer followed", |app, window_id| {
                let followed = with_session(app, window_id, |session| session.is_some());
                async_assert!(
                    !followed,
                    "Expected ctrl-c to leave the tab at its local shell"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "typed-reconnect-03-stopped"),
    ]);
    steps
}

/// The profile of the test's sshd: its key, this computer's user, host keys not checked.
const TEST_PROFILE: &str = "zap-ng-test-sshd";

/// Puts the profile of the test's sshd in place of every profile, with its secrets in memory.
fn seed_sshd_profile() -> TestStep {
    seed_sshd_profile_with(false)
}

/// [`seed_sshd_profile`]; `over_network` reaches the sshd through the test's network, with
/// keepalives every second and a connect timeout of two seconds.
fn seed_sshd_profile_with(over_network: bool) -> TestStep {
    TestStep::new("Seed the profile of the test's sshd")
        .with_action(move |app, _, _| {
            let sshd = LOCAL_SSHD.get().expect("the test's sshd runs");
            let mut settings = ProfileSettings {
                host: Some("127.0.0.1".to_owned()),
                port: Some(sshd.port),
                user: Some(std::env::var("USER").expect("USER is set")),
                auth: Some(AuthMethod::PublicKey),
                private_keys: Some(vec![sshd.directory.join("client").display().to_string()]),
                ..Default::default()
            };
            if over_network {
                settings.port = Some(network_port(sshd.port));
                settings.keepalive_interval = Some(1000);
                settings.keepalive_count_max = Some(2);
                settings.ready_timeout = Some(2000);
            }
            let profile = Profile {
                id: TEST_PROFILE.to_owned(),
                name: "Test sshd".to_owned(),
                settings,
                ..Default::default()
            };
            let profiles = app.read(SshProfiles::handle);
            profiles.update(app, |profiles, ctx| {
                profiles.set_secret_store(Box::new(MemorySecretStore::default()));
                profiles.update(ctx, |document| {
                    *document = ProfilesDocument::default();
                    document.options.verify_host_keys = false;
                    document.profiles.push(profile);
                });
            });
        })
        .set_post_step_pause(Duration::from_millis(500))
}

/// A tab opened from a profile whose connection is lost connects again by itself, and is
/// open again; lost once more, Esc starts an attempt at once, and Stop reconnecting stops
/// them, the tab staying at its local shell.
pub fn profile_reconnect_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = open_profile_steps(false);
    steps.extend([
        shot(tag, "profile-reconnect-01-open"),
        drop_connections(),
        wait_for_retry(1),
        shot(tag, "profile-reconnect-02-waiting"),
        wait_reconnected(),
        shot(tag, "profile-reconnect-03-open-again"),
        stop_sshd(),
        wait_for_retry(3),
        // Esc connects at once, as any key does: the attempt it starts fails at once too,
        // well before the four seconds the third one waits for are over.
        press(&["escape"]),
        TestStep::new("Wait for the attempt Esc started to fail")
            .set_timeout(Duration::from_secs(3))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session waits for a later attempt", |app, window_id| {
                let seen = with_session(app, window_id, |session| {
                    session.map(|session| (session.waits_for_retry(), session.retry()))
                });
                async_assert!(
                    matches!(seen, Some((true, Some(attempt))) if attempt >= 4),
                    "Expected Esc to connect at once, found {seen:?}"
                )
            }),
        toolbar(
            "Stop reconnecting",
            SshSessionToolbarAction::StopReconnecting,
        ),
        TestStep::new("Wait for the attempts to stop")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session no longer connects", |app, window_id| {
                let seen = with_session(app, window_id, |session| {
                    session.map(|session| (session.waits_for_retry(), session.is_running()))
                });
                async_assert!(
                    seen == Some((false, false)),
                    "Expected Stop reconnecting to stop the attempts, found {seen:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "profile-reconnect-04-stopped"),
    ]);
    steps
}

/// The number of tabs, and of panes in the tab in front.
fn tabs_and_panes(app: &mut App, window_id: WindowId) -> (usize, usize) {
    let workspace = workspace_view(app, window_id);
    workspace.read(app, |workspace, ctx| {
        (
            workspace.tab_count(),
            workspace.active_tab_pane_group().as_ref(ctx).pane_count(),
        )
    })
}

/// The dialog of ssh's questions as it stands in a window, for a test to tell which one it is.
struct ShownPrompt {
    title: Option<String>,
    question: Option<SshPrompt>,
}

impl ShownPrompt {
    fn asks_about_host_key(&self) -> bool {
        matches!(self.question, Some(SshPrompt::HostKey { .. }))
    }
}

impl std::fmt::Display for ShownPrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.title, &self.question) {
            (None, _) => write!(f, "no dialog"),
            (Some(title), None) => write!(f, "the dialog {title:?}"),
            (Some(title), Some(question)) => write!(f, "the dialog {title:?} for {question:?}"),
        }
    }
}

fn shown_prompt(app: &App, window_id: WindowId) -> ShownPrompt {
    let (title, question) = first_view::<SshPromptView>(app, window_id)
        .map(|prompt| {
            prompt.read(app, |prompt, _| {
                (prompt.shown_title(), prompt.shown_question().cloned())
            })
        })
        .unwrap_or_default();
    ShownPrompt { title, question }
}

/// "Run in split pane" in the menu of a profile's row connects the profile in a pane beside
/// the focused one, in the same tab: from the tree beside the terminal, from the settings
/// page's list beside the settings. Host keys are checked here, so that ssh asks
/// about the test sshd's key: the question shows only when the new pane's shell has the
/// environment through which ssh reaches the application.
pub fn profile_split_pane_steps(tag: &str) -> Vec<TestStep> {
    vec![
        wait_until_bootstrapped_single_pane_for_tab(0),
        seed_sshd_profile(),
        TestStep::new("Have host keys checked")
            .with_action(|app, _, _| {
                let profiles = app.read(SshProfiles::handle);
                profiles.update(app, |profiles, ctx| {
                    profiles.update(ctx, |document| {
                        document.options.verify_host_keys = true;
                    });
                });
            })
            .set_post_step_pause(Duration::from_millis(500)),
        TestStep::new("Open the profile tree")
            .with_action(|app, window_id, _| {
                let workspace = workspace_view(app, window_id);
                workspace.update(app, |workspace, ctx| workspace.show_ssh_profile_tree(ctx));
            })
            .set_post_step_pause(Duration::from_millis(500)),
        tree(
            "Open the menu of the profile's row",
            SshProfileTreeAction::OpenMenu {
                target: Some(TreeRowId::Profile(TEST_PROFILE.to_owned())),
                position: pathfinder_geometry::vector::vec2f(60., 90.),
            },
        ),
        shot(tag, "profile-split-01-menu"),
        press(&["escape"]),
        tree(
            "Run the profile in a split pane",
            SshProfileTreeAction::LaunchInSplitPane(TEST_PROFILE.to_owned()),
        ),
        TestStep::new("Wait for ssh's question about the host key")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the host key dialog is shown", |app, window_id| {
                let shown = shown_prompt(app, window_id);
                async_assert!(
                    shown.asks_about_host_key(),
                    "Expected the dialog about the host key for the split pane's ssh, found {shown}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "profile-split-02-host-key"),
        prompt("Accept the host key once", SshPromptAction::AcceptOnce),
        TestStep::new("Wait for the profile's session to open in the split pane")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session is open", |app, window_id| {
                let seen = with_session(app, window_id, |session| {
                    session.map(|session| (session.is_typed(), session.state()))
                });
                let shown = shown_prompt(app, window_id);
                async_assert!(
                    seen == Some((false, SessionState::Open)),
                    "Expected the profile's session to open, found {seen:?} and {shown}"
                )
            })
            .add_named_assertion("the tab has two panes", |app, window_id| {
                let seen = tabs_and_panes(app, window_id);
                async_assert!(
                    seen == (1, 2),
                    "Expected one tab with two panes, found {seen:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "profile-split-03-open"),
        // The same item in the settings page's list splits beside the settings.
        open_settings_page(),
        page(
            "Open the menu of the profile's row in the settings",
            SshProfilesPageAction::ToggleProfileMenu(TEST_PROFILE.to_owned()),
        ),
        shot(tag, "profile-split-04-settings-menu"),
        page(
            "Run the profile in a split pane from the settings",
            SshProfilesPageAction::LaunchInSplitPane(TEST_PROFILE.to_owned()),
        ),
        TestStep::new("Wait for the pane beside the settings")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion(
                "the settings' tab has a second pane, a terminal with the focus",
                |app, window_id| {
                    let seen = tabs_and_panes(app, window_id);
                    let focused = focused_session_state(app, window_id);
                    async_assert!(
                        seen == (2, 2) && focused.is_some(),
                        "Expected the settings' tab to hold two panes, the focused one a \
                         session of the profile; found {seen:?}, {focused:?}"
                    )
                },
            )
            .set_post_step_pause(Duration::from_secs(1)),
        // The key was accepted for one connection only, so ssh may ask again.
        TestStep::new("Accept the host key again if ssh asks")
            .with_action(|app, window_id, _| {
                if let Some(prompt) = first_view::<SshPromptView>(app, window_id)
                    && shown_prompt(app, window_id).asks_about_host_key()
                {
                    prompt.update(app, |prompt, ctx| {
                        prompt.handle_action(&SshPromptAction::AcceptOnce, ctx);
                    });
                }
            })
            .set_post_step_pause(Duration::from_secs(1)),
        TestStep::new("Wait for the session beside the settings to open")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session is open", |app, window_id| {
                let seen = focused_session_state(app, window_id);
                let shown = shown_prompt(app, window_id);
                async_assert!(
                    seen == Some(SessionState::Open),
                    "Expected the session beside the settings to open, found {seen:?} and {shown}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "profile-split-05-beside-settings"),
    ]
}

/// The state of the SSH session in the focused pane of the tab in front, if that pane is a
/// terminal with one.
fn focused_session_state(app: &mut App, window_id: WindowId) -> Option<SessionState> {
    let workspace = workspace_view(app, window_id);
    app.read(|ctx| {
        let pane_group = workspace.as_ref(ctx).active_tab_pane_group().as_ref(ctx);
        let terminal =
            pane_group.terminal_view_from_pane_id(pane_group.focused_pane_id(ctx), ctx)?;
        Some(SshSessions::as_ref(ctx).session(terminal.id())?.state())
    })
}

/// Opens a tab from the profile of the test's sshd, through the test's network when
/// `over_network`, and waits until its session is open.
pub(super) fn open_profile_steps(over_network: bool) -> Vec<TestStep> {
    vec![
        wait_until_bootstrapped_single_pane_for_tab(0),
        seed_sshd_profile_with(over_network),
        TestStep::new("Open the profile's tab")
            .with_action(|app, window_id, _| {
                let profile = app
                    .read(|ctx| SshProfiles::as_ref(ctx).find(TEST_PROFILE).cloned())
                    .expect("the profile was seeded");
                let workspace = workspace_view(app, window_id);
                app.dispatch_typed_action(
                    window_id,
                    &[workspace.id()],
                    &WorkspaceAction::LaunchSshProfile {
                        profile: Box::new(profile),
                        note_recent: false,
                    },
                );
            })
            .set_post_step_pause(Duration::from_millis(500)),
        TestStep::new("Wait for the profile's session to open")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session is open", |app, window_id| {
                let seen = with_session(app, window_id, |session| {
                    session.map(|session| (session.is_typed(), session.state()))
                });
                async_assert!(
                    seen == Some((false, SessionState::Open)),
                    "Expected the profile's session to open, found {seen:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
    ]
}

/// Waits through a network that went down: ssh hears nothing, gives the connection up when
/// its keepalives go unanswered, and the attempt made while the network is still down ends at
/// its connect timeout; the network up again, the next attempt opens.
fn network_outage_steps(tag: &str, name: &str) -> Vec<TestStep> {
    vec![
        network_down(),
        wait_for_retry(1),
        shot(tag, &format!("{name}-01-waiting")),
        wait_for_retry(2),
        network_up(),
        wait_reconnected(),
        shot(tag, &format!("{name}-02-open-again")),
    ]
}

/// A tab opened from a profile whose network goes down connects again once it is back; down
/// once more, Stop reconnecting ends the attempt that runs.
pub fn profile_network_outage_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = open_profile_steps(true);
    steps.extend(network_outage_steps(tag, "profile-outage"));
    steps.extend(stop_during_attempt_steps(tag, "profile-outage-03-stopped"));
    steps
}

/// An `ssh` typed into the local shell, attached to a zmx session on the host, whose
/// network goes down: once it is back, the ssh connects again and attaches to the same zmx
/// session, whose shell ZapNG warpifies again. Down once more, Stop reconnecting ends the
/// attempt that runs.
pub fn typed_network_outage_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = attach_test_zmx_steps_with(tag, false, typed_command_over_network());
    steps.extend(network_outage_steps(tag, "typed-outage"));
    steps.push(
        TestStep::new("Wait for the same zmx session to be attached again")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the zmx session is attached again", |app, window_id| {
                let terminal = first_view::<TerminalView>(app, window_id);
                let state = app.read(|ctx| {
                    terminal.map(|terminal| {
                        let model = terminal.as_ref(ctx).model.lock();
                        (
                            model.zmx_session().map(str::to_owned),
                            model.block_list().is_bootstrapped(),
                        )
                    })
                });
                async_assert!(
                    state == Some((Some(TEST_ZMX_SESSION.to_owned()), true)),
                    "Expected the zmx session to be attached and warpified again, found {state:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
    );
    steps.push(shot(tag, "typed-outage-03-zmx-again"));
    steps.extend(stop_during_attempt_steps(tag, "typed-outage-04-stopped"));
    steps
}

/// The zmx the test runs on the host: the first `zmx` on the test's own PATH.
pub fn test_zmx() -> Option<PathBuf> {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .map(|directory| directory.join("zmx"))
        .find(|candidate| candidate.is_file())
}

/// Checks that the test's host runs the zmx of [`test_zmx`], both in the commands ZapNG runs on
/// it beside the terminal and at the prompt of its login shell. With another zmx, such as an
/// older one the user has installed, a test could pass by what ZapNG falls back to.
fn assert_host_runs_test_zmx() {
    const LISTING: &str = "ZMX_SESSION_PREFIX= zmx list --short 2>/dev/null";
    const LOOKUP: &str = "command -v zmx";

    let expected = test_zmx().expect("the test finds zmx");
    let expected = expected.display().to_string();
    let listing = zmx::list_sessions_command();
    assert!(listing.contains(LISTING), "zmx is run by {listing:?}");
    let beside_the_terminal = listing.replace(LISTING, LOOKUP);
    let found = output_on_host(
        &typed_command(
            "-T ",
            &format!(" {}", shell_words::quote(&beside_the_terminal)),
        ),
        "",
    );
    assert_eq!(found.trim(), expected, "the zmx ZapNG runs on the host");

    // The space keeps the line out of the user's shell history where the shell is set so. The
    // brackets tell the answer from the line itself, which the terminal shows too.
    let typed = format!(" echo \"[$({LOOKUP})]\"; exit\n");
    let shown = output_on_host(&typed_command("-tt ", ""), &typed);
    assert!(
        shown.contains(&format!("[{expected}]")),
        "the login shell of the host should run {expected}, but it showed {shown:?}"
    );
}

/// What `ssh`, a command line, prints when `typed` is typed into it.
fn output_on_host(ssh: &str, typed: &str) -> String {
    let mut child = Command::new("sh")
        .args(["-c", ssh])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("ssh runs");
    // Dropped at the end of the statement, which closes the input.
    child
        .stdin
        .take()
        .expect("ssh's input")
        .write_all(typed.as_bytes())
        .expect("ssh takes the input");
    let output = child.wait_with_output().expect("ssh's output");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The step that runs [`assert_host_runs_test_zmx`], before anything is attached.
fn check_zmx_of_the_host() -> TestStep {
    TestStep::new("Check that the host runs the test's zmx")
        .with_action(|_, _, _| assert_host_runs_test_zmx())
}

/// The directory the test's zmx keeps its sessions in, apart from the user's own.
fn test_zmx_dir() -> PathBuf {
    LOCAL_SSHD
        .get()
        .expect("the test's sshd runs")
        .directory
        .join("zmx")
}

/// The zmx session the test attaches to.
pub(super) const TEST_ZMX_SESSION: &str = "zap-ng-test";

/// The zmx session the switch test moves the terminal to.
const TEST_ZMX_TARGET: &str = "zap-ng-test-2";

/// The other zmx client the switch test attaches to the test's session.
static OTHER_ZMX_CLIENT: std::sync::Mutex<Option<std::process::Child>> =
    std::sync::Mutex::new(None);

/// Ends the test's zmx sessions, whose servers would otherwise outlive the test, and the other
/// client the switch test started.
pub fn kill_test_zmx_session() {
    if let Some(mut child) = OTHER_ZMX_CLIENT.lock().ok().and_then(|mut c| c.take()) {
        let _ = child.kill();
        let _ = child.wait();
    }
    let (Some(zmx), Some(_)) = (test_zmx(), LOCAL_SSHD.get()) else {
        return;
    };
    let _ = Command::new(zmx)
        .args(["kill", TEST_ZMX_SESSION, TEST_ZMX_TARGET])
        .env("ZMX_DIR", test_zmx_dir())
        .env("ZMX_SESSION_PREFIX", "")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// The number of clients zmx lists for the test's session `name`.
pub(super) fn test_zmx_clients(name: &str) -> Option<u32> {
    let output = Command::new(test_zmx()?)
        .arg("list")
        .env("ZMX_DIR", test_zmx_dir())
        .env("ZMX_SESSION_PREFIX", "")
        .env_remove("ZMX_SESSION")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let listing = String::from_utf8_lossy(&output.stdout);
    let line = listing
        .lines()
        .find(|line| line.contains(&format!("name={name}\t")))?;
    line.split('\t')
        .find_map(|field| field.strip_prefix("clients="))
        .and_then(|count| count.parse().ok())
}

/// The zmx session the terminal reports being attached to.
fn reported_zmx_session(app: &mut App, window_id: WindowId) -> Option<String> {
    let terminal = first_view::<TerminalView>(app, window_id)?;
    app.read(|ctx| {
        terminal
            .as_ref(ctx)
            .model
            .lock()
            .zmx_session()
            .map(str::to_owned)
    })
}

/// Waits until the terminal stands at the prompt of the remote shell, warpified.
fn wait_for_warpified_remote_shell() -> TestStep {
    TestStep::new("Wait for the remote shell to be warpified")
        .set_timeout(Duration::from_secs(60))
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("the remote shell is warpified", |app, window_id| {
            let terminal = first_view::<TerminalView>(app, window_id);
            let at_remote_prompt = app.read(|ctx| {
                terminal.is_some_and(|terminal| {
                    let view = terminal.as_ref(ctx);
                    view.active_session_is_local(ctx) == Some(false) && !view.is_long_running()
                })
            });
            async_assert!(
                at_remote_prompt,
                "Expected the terminal to stand at the remote shell's prompt"
            )
        })
        .set_post_step_pause(Duration::from_secs(2))
}

/// The session at the terminal's prompt, when it is a subshell of `user` that the ssh
/// extension serves: it has the extension's host and runs its commands through it.
fn subshell_served_by_extension(
    app: &App,
    window_id: WindowId,
    user: &str,
) -> Option<std::sync::Arc<crate::terminal::model::session::Session>> {
    let terminal = first_view::<TerminalView>(app, window_id)?;
    app.read(|ctx| {
        let view = terminal.as_ref(ctx);
        let session = view.sessions(ctx).get(view.active_block_session_id()?)?;
        let executor = session.command_executor();
        let served = session.subshell_info().is_some()
            && session.user() == user
            && matches!(
                session.session_type(),
                SessionType::WarpifiedRemote { host_id: Some(_) }
            )
            && executor
                .as_any()
                .downcast_ref::<RemoteServerCommandExecutor>()
                .is_some();
        served.then_some(session)
    })
}

/// Runs `command`, which starts a shell, at the prompt of the terminal and has ZapNG
/// warpify that shell.
fn enter_warpified_subshell_steps(command: &'static str) -> Vec<TestStep> {
    vec![
        TestStep::new(&format!("Run {command}"))
            .with_action(move |app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| {
                        view.execute_command_or_set_pending(command, ctx);
                    });
                }
            })
            .set_post_step_pause(Duration::from_secs(4)),
        TestStep::new("Warpify the subshell")
            .with_action(move |app, window_id, _| {
                // ZapNG warpifies a known subshell command itself.
                if app.read(|ctx| WarpifySettings::as_ref(ctx).is_known_subshell_command(command)) {
                    return;
                }
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| {
                        use warpui::TypedActionView;
                        view.handle_action(&TerminalAction::TriggerSubshellBootstrap, ctx);
                    });
                }
            })
            .set_post_step_pause(Duration::from_secs(1)),
    ]
}

/// Completes a name every host has at the terminal's prompt.
fn complete_a_name_steps(tag: &str, picture: &str) -> Vec<TestStep> {
    vec![
        TestStep::new("Focus the input").with_action(|app, window_id, _| {
            let input = single_input_view_for_tab(app, window_id, 0);
            input.update(app, |_, ctx| ctx.focus_self());
        }),
        TestStep::new("Type the start of a name")
            .with_typed_characters(&["cd /usr/lo"])
            .set_post_step_pause(Duration::from_millis(500))
            .add_named_assertion(
                "the input holds the start of the name",
                input_contains_string(0, "cd /usr/lo".into()),
            ),
        TestStep::new("Press Tab after the start of a name").with_keystrokes(&["tab"]),
        TestStep::new("Wait for the name")
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion(
                "Tab completed the name",
                input_contains_string(0, "cd /usr/local/".into()),
            )
            .set_on_failure_handler("print the logs", print_logs),
        shot(tag, picture),
        TestStep::new("Clear the input")
            .with_keystrokes(&["ctrl-c"])
            .set_post_step_pause(Duration::from_millis(500)),
    ]
}

/// Whether `sudo` runs a command here without asking for a password.
pub fn sudo_needs_no_password() -> bool {
    Command::new("sudo")
        .args(["-n", "true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The uid that a command run through the server of the `sudo` shell reported.
static SUDO_SERVER_UID: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Behind an ssh session that the ssh extension serves: a plain subshell uses that
/// session's connection, and a shell entered with `sudo -s` inside it gets a connection of
/// its own to a server that runs as root, which a subshell of that shell uses in turn.
pub fn typed_subshells_extension_steps(tag: &str) -> Vec<TestStep> {
    fn served(step: &str, user: String) -> TestStep {
        TestStep::new(step)
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion(
                "the ssh extension serves the subshell",
                move |app, window_id| {
                    async_assert!(
                        subshell_served_by_extension(app, window_id, &user).is_some(),
                        "Expected a subshell of {user} that the ssh extension serves"
                    )
                },
            )
            .set_post_step_pause(Duration::from_secs(1))
    }
    let login_user = std::env::var("USER").unwrap_or_default();

    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.push(wait_for_warpified_remote_shell());

    steps.extend(enter_warpified_subshell_steps("zsh"));
    steps.push(served(
        "The ssh extension serves the plain subshell",
        login_user,
    ));
    steps.extend(complete_a_name_steps(tag, "sub-01-plain"));

    steps.extend(enter_warpified_subshell_steps("sudo -n -s"));
    steps.push(served(
        "The ssh extension serves the shell of sudo",
        "root".to_owned(),
    ));
    steps.push(
        TestStep::new("Run a command through the server of the sudo shell")
            .set_timeout(Duration::from_secs(20))
            .set_on_failure_handler("print the logs", print_logs)
            .with_action(|app, window_id, _| {
                let Some(session) = subshell_served_by_extension(app, window_id, "root") else {
                    return;
                };
                std::thread::spawn(move || {
                    let output =
                        futures::executor::block_on(session.execute_command("id -u", None, None));
                    let uid = output
                        .ok()
                        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
                    *SUDO_SERVER_UID.lock().expect("the uid's lock") = uid;
                });
            })
            .add_named_assertion("the server runs as root", |_, _| {
                let uid = SUDO_SERVER_UID.lock().expect("the uid's lock").clone();
                async_assert!(
                    uid.as_deref() == Some("0"),
                    "Expected the command to run as uid 0, found {uid:?}"
                )
            }),
    );
    steps.extend(complete_a_name_steps(tag, "sub-02-sudo"));

    steps.extend(enter_warpified_subshell_steps("zsh"));
    steps.push(served(
        "The ssh extension serves the subshell of root",
        "root".to_owned(),
    ));
    steps.push(shot(tag, "sub-03-under-sudo"));
    steps
}

/// Types the `ssh`, attaches to a zmx session in the remote shell and waits until ZapNG has
/// warpified the shell inside it. With `warpified_ssh` the remote shell is warpified first,
/// and the attach runs there as a command of its own, as the session toolbar runs it.
pub(super) fn attach_test_zmx_steps(tag: &str, warpified_ssh: bool) -> Vec<TestStep> {
    attach_test_zmx_steps_with(tag, warpified_ssh, typed_command("", ""))
}

/// [`attach_test_zmx_steps`], with `ssh` the line typed to reach the host.
fn attach_test_zmx_steps_with(tag: &str, warpified_ssh: bool, ssh: String) -> Vec<TestStep> {
    let zmx = test_zmx().expect("the test finds zmx");
    // As a user's shell has it: zmx on the PATH, so that a switch can run it by name.
    let bin = zmx.parent().expect("zmx is in a directory");
    let attach = format!(
        "export ZMX_DIR={} PATH={}:$PATH; ZMX_SESSION_PREFIX= zmx attach {TEST_ZMX_SESSION}",
        test_zmx_dir().display(),
        bin.display()
    );
    let mut steps = vec![
        wait_until_bootstrapped_single_pane_for_tab(0),
        check_zmx_of_the_host(),
    ];
    steps.extend(run_and_wait_open(ssh, TypedKind::Shell));
    if warpified_ssh {
        steps.push(wait_for_warpified_remote_shell());
        steps.push(shot(tag, "zmx-00-remote-warpified"));
    }
    steps.extend([
        TestStep::new("Attach to a zmx session in the remote shell")
            .with_action(move |app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    let attach = attach.clone();
                    terminal.update(app, |view, ctx| {
                        if warpified_ssh {
                            view.execute_command_or_set_pending(&attach, ctx);
                        } else {
                            view.write_to_pty(format!("{attach}\r").into_bytes(), ctx);
                        }
                    });
                }
            })
            .set_post_step_pause(Duration::from_millis(300)),
        TestStep::new("Let zmx start").set_post_step_pause(Duration::from_secs(5)),
        shot(tag, "zmx-00-attached"),
        TestStep::new("Wait for the shell in the zmx session to be warpified")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the zmx state", |app, window_id| {
                let terminal = first_view::<TerminalView>(app, window_id);
                let state = app.read(|ctx| {
                    terminal.map(|terminal| {
                        let model = terminal.as_ref(ctx).model.lock();
                        let active = model.block_list().active_block();
                        format!(
                            "session {:?}, foreground {:?}, bootstrapped {}, active block's \
                             session {:?}, attaching session {:?}, command {:?}",
                            model.zmx_session(),
                            model.zmx_foreground(),
                            model.block_list().is_bootstrapped(),
                            active.session_id(),
                            model.zmx_attaching_session(),
                            active.command_to_string(),
                        )
                    })
                });
                eprintln!("--- zmx state: {state:?}");
                print_logs(app, window_id)
            })
            .add_named_assertion("the zmx shell is warpified", |app, window_id| {
                let terminal = first_view::<TerminalView>(app, window_id);
                let state = app.read(|ctx| {
                    terminal.map(|terminal| {
                        let model = terminal.as_ref(ctx).model.lock();
                        let active = model.block_list().active_block();
                        (
                            model.zmx_session().map(str::to_owned),
                            model.block_list().is_bootstrapped(),
                            active.session_id().is_some()
                                && active.session_id() != model.zmx_attaching_session(),
                        )
                    })
                });
                async_assert!(
                    state == Some((Some(TEST_ZMX_SESSION.to_owned()), true, true)),
                    "Expected the shell in the zmx session to be warpified, found {state:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, "zmx-01-warpified"),
    ]);
    steps
}

/// Types the `ssh`, attaches to a zmx session in the remote shell and waits until ZapNG has
/// warpified the shell inside it; then Tab after `cd ` in the input opens the completions
/// menu and inserts nothing, and Tab after the start of a directory's name completes it.
pub fn typed_zmx_tab_steps(tag: &str, warpified_ssh: bool) -> Vec<TestStep> {
    let mut steps = attach_test_zmx_steps(tag, warpified_ssh);
    steps.extend([
        TestStep::new("Focus the input").with_action(|app, window_id, _| {
            let input = single_input_view_for_tab(app, window_id, 0);
            input.update(app, |_, ctx| ctx.focus_self());
        }),
        TestStep::new("Type cd")
            .with_typed_characters(&["cd "])
            .set_post_step_pause(Duration::from_millis(300))
            .add_named_assertion("the input holds cd", input_contains_string(0, "cd ".into())),
        TestStep::new("Press Tab")
            .with_keystrokes(&["tab"])
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion(
                "the completions menu is open",
                tab_completions_menu_is_open(0, true),
            )
            .add_named_assertion(
                "Tab inserted nothing",
                input_contains_string(0, "cd ".into()),
            )
            .set_on_failure_handler("print the logs", print_logs),
        shot(tag, "zmx-02-tab"),
        TestStep::new("Close the menu")
            .with_keystrokes(&["escape"])
            .set_post_step_pause(Duration::from_millis(500)),
        // A directory every host has, alone in starting so.
        TestStep::new("Type the start of a name")
            .with_typed_characters(&["/usr/lo"])
            .set_post_step_pause(Duration::from_millis(500))
            .add_named_assertion(
                "the input holds the start of the name",
                input_contains_string(0, "cd /usr/lo".into()),
            ),
        TestStep::new("Press Tab after the start of a name").with_keystrokes(&["tab"]),
        TestStep::new("Wait for the name")
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion(
                "Tab completed the name",
                input_contains_string(0, "cd /usr/local/".into()),
            )
            .set_on_failure_handler("print the logs", print_logs),
        shot(tag, "zmx-03-name"),
    ]);
    steps
}

/// Starts a second zmx client on the test's session, in a terminal of its own, that types a
/// key: it becomes the session's leader, as a terminal left attached elsewhere is.
fn start_other_zmx_client() {
    let zmx = test_zmx().expect("the test finds zmx");
    let script = r#"
import os, pty, select, subprocess, sys, time
master, slave = pty.openpty()
env = {k: v for k, v in os.environ.items() if k != "ZMX_SESSION"}
p = subprocess.Popen(sys.argv[1:], stdin=slave, stdout=slave, stderr=slave, env=env)
time.sleep(2)
os.write(master, b"\x05")
while p.poll() is None:
    if select.select([master], [], [], 0.2)[0]:
        os.read(master, 65536)
"#;
    let child = Command::new("python3")
        .args(["-c", script])
        .arg(&zmx)
        .args(["attach", TEST_ZMX_SESSION])
        .env("ZMX_DIR", test_zmx_dir())
        .env("ZMX_SESSION_PREFIX", "")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("python3 runs");
    *OTHER_ZMX_CLIENT.lock().expect("the client's lock") = Some(child);
}

/// Whether this computer, the test's ssh host, has an ssh extension for an integration
/// build: a `zap-ng-integration` built from the tree under test, installed by hand as
/// `~/.warp-dev/remote-server/oz-integration-<version>`.
pub fn test_ssh_extension_is_installed() -> bool {
    // A running test has a home of its own, and the ssh host the user's.
    let Some(home) = std::env::var_os("ORIGINAL_HOME").or_else(|| std::env::var_os("HOME")) else {
        return false;
    };
    std::fs::read_dir(Path::new(&home).join(".warp-dev/remote-server")).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("oz-integration-")
        })
    })
}

/// The same behind an ssh session that the ssh extension serves: the shell of the zmx
/// session is served by that session's connection, as the remote shell around it is.
pub fn typed_zmx_shared_extension_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = typed_zmx_tab_steps(tag, true);
    steps.push(
        TestStep::new("The ssh extension serves the shell of the zmx session")
            .set_timeout(Duration::from_secs(10))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session has the extension's host", |app, window_id| {
                let terminal = first_view::<TerminalView>(app, window_id);
                let served = app.read(|ctx| {
                    terminal.is_some_and(|terminal| {
                        let view = terminal.as_ref(ctx);
                        view.active_block_session_id()
                            .and_then(|session_id| view.sessions(ctx).get(session_id))
                            .is_some_and(|session| {
                                let in_zmx = session
                                    .subshell_info()
                                    .as_ref()
                                    .is_some_and(|info| info.warpified_for_zmx);
                                let has_host = matches!(
                                    session.session_type(),
                                    SessionType::WarpifiedRemote { host_id: Some(_) }
                                );
                                let executor = session.command_executor();
                                in_zmx
                                    && has_host
                                    && executor
                                        .as_any()
                                        .downcast_ref::<RemoteServerCommandExecutor>()
                                        .is_some()
                            })
                    })
                });
                async_assert!(
                    served,
                    "Expected the shell of the zmx session to use the ssh extension"
                )
            }),
    );
    steps
}

/// The session of the shell that stood in the terminal when [`note_shell_before_switch`] ran.
static SHELL_BEFORE_SWITCH: std::sync::Mutex<Option<SessionId>> = std::sync::Mutex::new(None);

/// Notes which shell stands in the terminal, for [`wait_for_warpified_zmx_target`].
fn note_shell_before_switch() -> TestStep {
    TestStep::new("Note the shell the terminal is switched from").with_action(
        |app, window_id, _| {
            let shell = first_view::<TerminalView>(app, window_id).and_then(|terminal| {
                app.read(|ctx| {
                    let model = terminal.as_ref(ctx).model.lock();
                    model.block_list().active_block().session_id()
                })
            });
            *SHELL_BEFORE_SWITCH.lock().expect("no step has panicked") = shell;
        },
    )
}

/// Waits, after a switch, until the shell in the other zmx session is warpified and stands at an
/// empty prompt. The bootstrap is typed into it once it stands at its prompt, and the terminal
/// shows it until the shell runs it. Until then the shell of the session left still counts as
/// the terminal's, a warpified one, so it is told from the new one by its session.
fn wait_for_warpified_zmx_target() -> TestStep {
    wait_for_warpified_zmx_session(TEST_ZMX_TARGET)
}

/// [`wait_for_warpified_zmx_target`], for a switch to the session `target`.
fn wait_for_warpified_zmx_session(target: &'static str) -> TestStep {
    TestStep::new("Wait for the shell in the other zmx session to be warpified")
        .set_timeout(Duration::from_secs(30))
        .set_on_failure_handler("print the last blocks", |app, window_id| {
            print_last_blocks(app, window_id);
            print_logs(app, window_id)
        })
        .add_named_assertion(
            "the other shell is at an empty prompt",
            move |app, window_id| {
                let left = *SHELL_BEFORE_SWITCH.lock().expect("no step has panicked");
                let state = first_view::<TerminalView>(app, window_id).map(|terminal| {
                    app.read(|ctx| {
                        let view = terminal.as_ref(ctx);
                        // Before the model is locked: it locks the model itself.
                        let running = view.is_long_running();
                        let input = view.input().as_ref(ctx).buffer_text(ctx);
                        let model = view.model.lock();
                        let active = model.block_list().active_block();
                        let shell = active.session_id();
                        let warpified = model.zmx_session() == Some(target)
                            && model.block_list().is_bootstrapped()
                            && active.has_received_precmd()
                            && shell.is_some()
                            && shell != left
                            && shell != model.zmx_attaching_session();
                        (warpified, running, active.command_to_string(), input)
                    })
                });
                let at_empty_prompt =
                    state
                        .as_ref()
                        .is_some_and(|(warpified, running, command, input)| {
                            *warpified && !running && command.trim().is_empty() && input.is_empty()
                        });
                async_assert!(
                    at_empty_prompt,
                    "Expected the shell in {target} to be warpified with nothing typed, \
                 found (warpified, running, command, input) {state:?}"
                )
            },
        )
        .set_post_step_pause(Duration::from_secs(1))
}

/// The command and the output of each block that takes room in the terminal, on the screen or
/// scrolled off it. A block without height, such as the one the local shell started in, holds
/// text that cannot be seen however far one scrolls.
fn shown_blocks(app: &mut App, window_id: WindowId) -> Vec<String> {
    let Some(terminal) = first_view::<TerminalView>(app, window_id) else {
        return Vec::new();
    };
    app.read(|ctx| {
        let model = terminal.as_ref(ctx).model.lock();
        let blocks = model.block_list().blocks().iter();
        blocks
            .filter(|block| block.is_visible(&TranscriptScope::Terminal))
            .map(|block| {
                let output = block
                    .output_grid()
                    .contents_to_string_with_secrets_unobfuscated(false, None);
                format!("{}\n{output}", block.command_to_string())
            })
            .collect()
    })
}

/// Checks that no part of the script that warpified a shell is left on the screen.
fn check_no_script_is_shown() -> TestStep {
    TestStep::new("Look for the script that warpified the shell")
        .set_timeout(Duration::from_secs(5))
        .set_on_failure_handler("print the last blocks", |app, window_id| {
            print_last_blocks(app, window_id);
            print_logs(app, window_id)
        })
        .add_named_assertion("no script is on the screen", |app, window_id| {
            // The first line typed, and the body that follows it into a shell on a host.
            let script = shown_blocks(app, window_id).into_iter().find(|block| {
                block.contains("WARP_HONOR_PS1") || block.contains("WARP_BOOTSTRAP_VAR")
            });
            async_assert!(
                script.is_none(),
                "Expected no script on the screen, found {script:?}"
            )
        })
}

/// Scrolls the terminal by `action`.
fn scroll_terminal(step: &str, action: TerminalAction) -> TestStep {
    TestStep::new(step)
        .with_action(move |app, window_id, _| {
            if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                terminal.update(app, |view, ctx| view.handle_action(&action, ctx));
            }
        })
        .set_post_step_pause(Duration::from_millis(300))
}

/// Checks that no part of the script that warpified a shell is left, and takes a picture named
/// `name` of the terminal scrolled up all the way.
fn no_script_is_left_steps(tag: &str, name: &str) -> Vec<TestStep> {
    vec![
        check_no_script_is_shown(),
        scroll_terminal("Scroll up all the way", TerminalAction::Home),
        shot(tag, name),
        scroll_terminal("Scroll down again", TerminalAction::End),
    ]
}

/// Checks that the shell switched to is said to come from an attach to its session `target`:
/// the banner above it and the flag beside it show that command.
fn check_banner_names_zmx_session(target: &'static str) -> TestStep {
    TestStep::new("Look at the command the banner names")
        .set_timeout(Duration::from_secs(5))
        .add_named_assertion("it attaches to the session", move |app, window_id| {
            let command = first_view::<TerminalView>(app, window_id).and_then(|terminal| {
                app.read(|ctx| {
                    let view = terminal.as_ref(ctx);
                    let session = view.active_block_session_id()?;
                    let session = view.sessions(ctx).get(session)?;
                    let subshell = session.subshell_info().as_ref()?;
                    Some(subshell.spawning_command.clone())
                })
            });
            async_assert!(
                command == Some(format!("zmx attach {target}")),
                "Expected the banner to name an attach to {target}, found {command:?}"
            )
        })
}

/// What the switch test prints in the first session, before it leaves it.
const LEFT_ON_THE_SCREEN: &str = "zap-ng-was-here";

/// Checks that `times` of the blocks shown hold what was printed in the first session: the
/// command's own, and once the terminal is back there, the one with the session's screen.
fn check_what_was_left_is_shown(times: usize) -> TestStep {
    TestStep::new("Look for what was printed in the session")
        .set_timeout(Duration::from_secs(10))
        .set_on_failure_handler("print the last blocks", |app, window_id| {
            print_last_blocks(app, window_id);
            print_logs(app, window_id)
        })
        .add_named_assertion("it is on the screen", move |app, window_id| {
            let holds = |block: &String| {
                let mut lines = block.lines().skip(1);
                lines.any(|line| line.trim() == LEFT_ON_THE_SCREEN)
            };
            let blocks = shown_blocks(app, window_id);
            let found = blocks.iter().filter(|block| holds(block)).count();
            async_assert!(
                found == times,
                "Expected {LEFT_ON_THE_SCREEN} in {times} blocks, found it in {found}"
            )
        })
}

/// Prints what the terminal shows of its last blocks, commands included: a bootstrap that a
/// shell did not run stands at its prompt.
fn print_last_blocks(app: &mut App, window_id: WindowId) {
    const BLOCKS_PRINTED: usize = 3;

    let Some(terminal) = first_view::<TerminalView>(app, window_id) else {
        return;
    };
    app.read(|ctx| {
        let model = terminal.as_ref(ctx).model.lock();
        let blocks = model.block_list().blocks();
        for block in &blocks[blocks.len().saturating_sub(BLOCKS_PRINTED)..] {
            eprintln!(
                "--- block of session {:?}, finished {}, command {:?}, output:\n{}",
                block.session_id(),
                block.finished(),
                block.command_to_string(),
                block
                    .output_grid()
                    .contents_to_string_with_secrets_unobfuscated(false, None)
                    .trim_end(),
            );
        }
    });
}

/// With a second client attached to the test's zmx session and leading it, switching the
/// terminal to another session from its zmx menu moves the terminal, not the other client.
/// The shell there is warpified, as is the first one when the terminal is switched back to it,
/// and the screen shows what was in the session without the scripts that did it.
pub fn typed_zmx_switch_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = attach_test_zmx_steps(tag, false);
    steps.extend(no_script_is_left_steps(tag, "zmx-01b-scrolled-up"));
    steps.extend([
        TestStep::new("Print something in the first session").with_action(|app, window_id, _| {
            if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                terminal.update(app, |view, ctx| {
                    let command = format!("echo {LEFT_ON_THE_SCREEN}");
                    view.execute_command_or_set_pending(&command, ctx);
                });
            }
        }),
        check_what_was_left_is_shown(1),
        TestStep::new("Attach a second client that leads the session")
            .with_action(|_, _, _| start_other_zmx_client())
            .set_timeout(Duration::from_secs(15))
            .add_named_assertion("the session has two clients", |_, _| {
                let clients = test_zmx_clients(TEST_ZMX_SESSION);
                async_assert!(
                    clients == Some(2),
                    "Expected two clients, found {clients:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(3)),
        // A zmx that names the terminal's client switches it by its id, an older one by
        // detaching and attaching again.
        TestStep::new("Say which way the switch goes").with_action(|app, window_id, _| {
            let client = first_view::<TerminalView>(app, window_id)
                .and_then(|terminal| app.read(|ctx| terminal.as_ref(ctx).zmx_client()));
            eprintln!("--- switching the zmx client {client:?}");
        }),
        note_shell_before_switch(),
        toolbar_on_listed_host("Switch to another session from the zmx menu", |host| {
            SshSessionToolbarAction::SwitchZmx(host, TEST_ZMX_TARGET.to_owned())
        })
        .set_timeout(Duration::from_secs(30))
        .add_named_assertion("the terminal is in the other session", |app, window_id| {
            let session = reported_zmx_session(app, window_id);
            async_assert!(
                session.as_deref() == Some(TEST_ZMX_TARGET),
                "Expected the terminal in {TEST_ZMX_TARGET}, found {session:?}"
            )
        })
        .add_named_assertion("zmx moved the client by its id", |app, window_id| {
            // Detaching and attaching again, the fallback, types the attach into the shell.
            let typed = first_view::<TerminalView>(app, window_id).is_some_and(|terminal| {
                app.read(|ctx| {
                    let model = terminal.as_ref(ctx).model.lock();
                    model.block_list().blocks().iter().any(|block| {
                        block
                            .command_to_string()
                            .contains(&format!("attach {TEST_ZMX_TARGET}"))
                    })
                })
            });
            let client = first_view::<TerminalView>(app, window_id)
                .and_then(|terminal| app.read(|ctx| terminal.as_ref(ctx).zmx_client()));
            async_assert!(
                client.is_none() || !typed,
                "Expected zmx to move the client {client:?} without typing an attach"
            )
        })
        .add_named_assertion("the other client stayed", |_, _| {
            let clients = test_zmx_clients(TEST_ZMX_SESSION);
            async_assert!(
                clients == Some(1),
                "Expected one client left, found {clients:?}"
            )
        })
        .set_on_failure_handler("print the switch state", |app, window_id| {
            let session = reported_zmx_session(app, window_id);
            let terminal = first_view::<TerminalView>(app, window_id);
            let state = app.read(|ctx| {
                terminal.map(|terminal| {
                    let view = terminal.as_ref(ctx);
                    let pending = view.has_pending_command_or_awaiting_completion(ctx);
                    let input = view.input().as_ref(ctx).buffer_text(ctx);
                    let model = view.model.lock();
                    let active = model.block_list().active_block();
                    format!(
                        "pending {pending}, input {input:?}, active block {:?} finished {}",
                        active.command_to_string(),
                        active.finished(),
                    )
                })
            });
            eprintln!(
                "--- zmx switch state: session {session:?}, clients {:?} and {:?}, {state:?}",
                test_zmx_clients(TEST_ZMX_SESSION),
                test_zmx_clients(TEST_ZMX_TARGET),
            );
            print_logs(app, window_id)
        }),
        wait_for_warpified_zmx_target(),
        shot(tag, "zmx-03-switched"),
    ]);
    steps.extend(no_script_is_left_steps(tag, "zmx-03a-scrolled-up"));
    steps.extend([
        check_banner_names_zmx_session(TEST_ZMX_TARGET),
        note_shell_before_switch(),
        toolbar_on_listed_host("Switch back from the zmx menu", |host| {
            SshSessionToolbarAction::SwitchZmx(host, TEST_ZMX_SESSION.to_owned())
        })
        .set_timeout(Duration::from_secs(30))
        .add_named_assertion("the terminal is in the first session", |app, window_id| {
            let session = reported_zmx_session(app, window_id);
            async_assert!(
                session.as_deref() == Some(TEST_ZMX_SESSION),
                "Expected the terminal in {TEST_ZMX_SESSION}, found {session:?}"
            )
        })
        .set_on_failure_handler("print the logs", print_logs),
        wait_for_warpified_zmx_session(TEST_ZMX_SESSION),
        shot(tag, "zmx-03b-switched-back"),
    ]);
    steps.extend(no_script_is_left_steps(tag, "zmx-03c-scrolled-up"));
    steps.extend([
        check_banner_names_zmx_session(TEST_ZMX_SESSION),
        check_what_was_left_is_shown(2),
    ]);
    steps
}

/// The zmx session the toolbar marks as the tab's own.
fn toolbar_zmx_session(app: &mut App, window_id: WindowId) -> Option<String> {
    let toolbar = first_view::<SshSessionToolbar>(app, window_id)?;
    app.read(|ctx| toolbar.as_ref(ctx).own_zmx_session_for_test(ctx))
}

/// The toolbar has lost track of the zmx session its tab is in, while the terminal still
/// reports it and a program runs in the session's shell: a switch from the toolbar's zmx
/// menu moves the terminal out of that session, and types no attach into the program.
pub fn typed_zmx_switch_untracked_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = attach_test_zmx_steps(tag, true);
    steps.extend([
        // A program that reads what is typed, as an agent's prompt does.
        TestStep::new("Run a program in the session's shell")
            .with_action(|app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| {
                        view.execute_command_or_set_pending("cat", ctx);
                    });
                }
            })
            .set_timeout(Duration::from_secs(20))
            .add_named_assertion("the program runs", |app, window_id| {
                let running = first_view::<TerminalView>(app, window_id)
                    .is_some_and(|terminal| app.read(|ctx| terminal.as_ref(ctx).is_long_running()));
                async_assert!(running, "Expected cat to be running in the session")
            }),
        TestStep::new("Make the toolbar lose track of the session")
            .with_action(|app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    SshSessions::handle(app).update(app, |sessions, ctx| {
                        sessions.forget_zmx_for_test(terminal.id(), ctx);
                    });
                }
            })
            .add_named_assertion("the toolbar marks no session", |app, window_id| {
                let session = toolbar_zmx_session(app, window_id);
                async_assert!(
                    session.is_none(),
                    "Expected the toolbar to mark no session, found {session:?}"
                )
            }),
        note_shell_before_switch(),
        toolbar_on_listed_host("Switch to another session from the zmx menu", |host| {
            SshSessionToolbarAction::SwitchZmx(host, TEST_ZMX_TARGET.to_owned())
        })
        .set_timeout(Duration::from_secs(30))
        .add_named_assertion("the terminal is in the other session", |app, window_id| {
            let session = reported_zmx_session(app, window_id);
            async_assert!(
                session.as_deref() == Some(TEST_ZMX_TARGET),
                "Expected the terminal in {TEST_ZMX_TARGET}, found {session:?}"
            )
        })
        .add_named_assertion("the terminal left the first session", |_, _| {
            let clients = test_zmx_clients(TEST_ZMX_SESSION);
            async_assert!(
                clients == Some(0),
                "Expected no client left in {TEST_ZMX_SESSION}, found {clients:?}"
            )
        })
        .set_on_failure_handler("print the logs", print_logs),
        wait_for_warpified_zmx_target(),
        TestStep::new("See which session the toolbar marks")
            .set_timeout(Duration::from_secs(5))
            .add_named_assertion("the toolbar marks the other session", |app, window_id| {
                let session = toolbar_zmx_session(app, window_id);
                async_assert!(
                    session.as_deref() == Some(TEST_ZMX_TARGET),
                    "Expected the toolbar to mark {TEST_ZMX_TARGET}, found {session:?}"
                )
            }),
        shot(tag, "zmx-04-switched-untracked"),
    ]);
    steps.extend(no_script_is_left_steps(tag, "zmx-04a-scrolled-up"));
    steps
}

/// The terminal the busy-terminal test runs its program in.
static BUSY_TERMINAL: std::sync::Mutex<Option<warpui::EntityId>> = std::sync::Mutex::new(None);

/// The terminal [`BUSY_TERMINAL`] names, and the zmx session each other terminal of the
/// window reports.
fn busy_terminal_and_the_others(
    app: &mut App,
    window_id: WindowId,
) -> (
    Option<warpui::ViewHandle<TerminalView>>,
    Vec<Option<String>>,
) {
    let busy = BUSY_TERMINAL.lock().ok().and_then(|id| *id);
    let terminals = app
        .views_of_type::<TerminalView>(window_id)
        .unwrap_or_default();
    let others = app.read(|ctx| {
        terminals
            .iter()
            .filter(|terminal| Some(terminal.id()) != busy)
            .map(|terminal| terminal.as_ref(ctx).zmx_session())
            .collect()
    });
    let busy = terminals
        .into_iter()
        .find(|terminal| Some(terminal.id()) == busy);
    (busy, others)
}

/// A program runs in the remote shell of a typed `ssh` that is in no zmx session: a click on
/// a session in the toolbar's zmx menu opens a new tab attached to it, and nothing is typed
/// into the program.
pub fn typed_zmx_click_while_busy_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = vec![
        wait_until_bootstrapped_single_pane_for_tab(0),
        check_zmx_of_the_host(),
    ];
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.extend([
        // A program that shows what is typed into it, as an agent's prompt takes it.
        TestStep::new("Run a program in the remote shell")
            .with_action(|app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    if let Ok(mut busy) = BUSY_TERMINAL.lock() {
                        *busy = Some(terminal.id());
                    }
                    terminal.update(app, |view, ctx| {
                        view.write_to_pty(b"cat\r".to_vec(), ctx);
                    });
                }
            })
            .set_post_step_pause(Duration::from_secs(2)),
        toolbar_on_listed_host("Click a session in the zmx menu", |host| {
            SshSessionToolbarAction::SwitchZmx(host, TEST_ZMX_SESSION.to_owned())
        })
        .set_timeout(Duration::from_secs(60))
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("a new tab is in the session", |app, window_id| {
            let (_, others) = busy_terminal_and_the_others(app, window_id);
            async_assert!(
                others
                    .iter()
                    .any(|session| session.as_deref() == Some(TEST_ZMX_SESSION)),
                "Expected another terminal in {TEST_ZMX_SESSION}, found {others:?}"
            )
        })
        .set_post_step_pause(Duration::from_secs(2)),
        shot(tag, "zmx-05-new-tab-while-busy"),
        TestStep::new("See what the program was given")
            .set_timeout(Duration::from_secs(5))
            .add_named_assertion("the program is left as it was", |app, window_id| {
                let (busy, _) = busy_terminal_and_the_others(app, window_id);
                let seen = busy.map(|terminal| {
                    app.read(|ctx| {
                        let view = terminal.as_ref(ctx);
                        // Before the model is locked: it locks the model itself.
                        let running = view.is_long_running();
                        let model = view.model.lock();
                        let output = model
                            .block_list()
                            .active_block()
                            .output_grid()
                            .contents_to_string_with_secrets_unobfuscated(false, None);
                        (running, model.zmx_session().map(str::to_owned), output)
                    })
                });
                let untouched = seen.as_ref().is_some_and(|(running, session, output)| {
                    *running && session.is_none() && !output.contains("zmx")
                });
                async_assert!(
                    untouched,
                    "Expected the program to run on with nothing typed into it, found {seen:?}"
                )
            }),
    ]);
    steps
}

/// The output of the command running in the terminal, when one runs.
fn running_output(app: &App, window_id: WindowId) -> Option<String> {
    let terminal = first_view::<TerminalView>(app, window_id)?;
    app.read(|ctx| {
        let view = terminal.as_ref(ctx);
        if !view.is_long_running() {
            return None;
        }
        let model = view.model.lock();
        Some(
            model
                .block_list()
                .active_block()
                .output_grid()
                .contents_to_string_with_secrets_unobfuscated(false, None),
        )
    })
}

/// The ssh of a host on the Warpify denylist is followed by the toolbar and left as it is:
/// the terminal stays in the local shell's running `ssh`, and nothing is typed into it.
pub fn typed_denylisted_host_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.push(
        TestStep::new("Give ZapNG the time it takes to warpify a remote shell")
            .set_post_step_pause(Duration::from_secs(12)),
    );
    steps.push(shot(tag, "denylisted-01-left-alone"));
    steps.push(
        TestStep::new("The remote shell is left alone")
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the session is the local shell's", |app, window_id| {
                let terminal = first_view::<TerminalView>(app, window_id);
                let seen = app.read(|ctx| {
                    terminal.map(|terminal| {
                        let view = terminal.as_ref(ctx);
                        (view.active_session_is_local(ctx), view.is_long_running())
                    })
                });
                async_assert!(
                    seen == Some((Some(true), true)),
                    "Expected the local shell's ssh to be still running, found {seen:?}"
                )
            })
            .add_named_assertion("no script was typed", |app, window_id| {
                let output = running_output(app, window_id).unwrap_or_default();
                async_assert!(
                    !output.contains("WARP") && !output.contains("hook"),
                    "Expected only the remote shell's prompt, found {output:?}"
                )
            }),
    );
    steps
}

/// The regular expression that has the test's stand-in for `su` taken for a known subshell
/// command.
pub const PASSWORD_THEN_SHELL_PATTERN: &str = "^python3 -c .*";

/// A stand-in for `su`: it says that a line editor reads, as a shell does, asks for a
/// password, which it takes whatever it is, and then becomes a shell.
const PASSWORD_THEN_SHELL: &str = "python3 -c 'import getpass,os,sys; \
     sys.stdout.write(chr(27)+\"[?2004h\"); sys.stdout.flush(); getpass.getpass(); \
     os.execvp(\"zsh\",[\"zsh\"])'";

/// The login password of the user running the test, for the part that runs the real `su`.
pub const SU_PASSWORD_VARIABLE: &str = "ZAP_NG_TEST_SU_PASSWORD";

/// Runs `command`, which asks for a password before it becomes a shell, in the warpified
/// remote shell: while the password is asked for nothing is typed, and once `password` is
/// given the shell is warpified without asking.
fn password_then_warpified_steps(
    tag: &str,
    picture: &str,
    command: String,
    password: String,
    user: String,
) -> Vec<TestStep> {
    let asked = |app: &mut App, window_id: WindowId| {
        let output = running_output(app, window_id).unwrap_or_default();
        async_assert!(
            output.trim() == "Password:",
            "Expected the password prompt alone, found {output:?}"
        )
    };
    vec![
        TestStep::new(&format!(
            "Run {}",
            command.split('\'').next().unwrap_or_default()
        ))
        .with_action(move |app, window_id, _| {
            if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                terminal.update(app, |view, ctx| {
                    view.execute_command_or_set_pending(&command, ctx);
                });
            }
        })
        .set_timeout(Duration::from_secs(20))
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("the password is asked for", asked),
        TestStep::new("Give ZapNG the time it takes to warpify a subshell")
            .set_post_step_pause(Duration::from_secs(10)),
        TestStep::new("Nothing was typed at the password prompt")
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the password prompt stands alone", asked),
        shot(tag, &format!("{picture}-asked")),
        TestStep::new("Focus the terminal").with_action(|app, window_id, _| {
            if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                terminal.update(app, |_, ctx| ctx.focus_self());
            }
        }),
        TestStep::new("Give the password").with_typed_characters(&[&format!("{password}\n")]),
        TestStep::new("The shell is warpified without asking")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion(
                "the ssh extension serves the shell",
                move |app, window_id| {
                    async_assert!(
                        subshell_served_by_extension(app, window_id, &user).is_some(),
                        "Expected a warpified shell of {user} that the ssh extension serves"
                    )
                },
            )
            .set_post_step_pause(Duration::from_secs(1)),
        shot(tag, &format!("{picture}-warpified")),
    ]
}

/// Behind an ssh session that the ssh extension serves, a known subshell command that asks
/// for a password first: the script waits until a shell reads. With the login password in
/// `ZAP_NG_TEST_SU_PASSWORD`, the same with the real `su`.
pub fn typed_subshell_behind_password_steps(tag: &str) -> Vec<TestStep> {
    let login_user = std::env::var("USER").unwrap_or_default();
    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.push(wait_for_warpified_remote_shell());
    steps.extend(password_then_warpified_steps(
        tag,
        "password-01-stand-in",
        PASSWORD_THEN_SHELL.to_owned(),
        "anything".to_owned(),
        login_user.clone(),
    ));
    if let Ok(password) = std::env::var(SU_PASSWORD_VARIABLE) {
        steps.extend(password_then_warpified_steps(
            tag,
            "password-02-su",
            format!("su {login_user}"),
            password,
            login_user,
        ));
    }
    steps
}

/// What the terminal's prompt stands at: the session there, the hop recorded for it when
/// an `ssh` typed inside an SSH session started it, and whether an ssh extension serves it.
fn session_at_prompt(
    app: &App,
    window_id: WindowId,
) -> Option<(
    std::sync::Arc<crate::terminal::model::session::Session>,
    Option<::remote_server::nested::Hop>,
    bool,
)> {
    let terminal = first_view::<TerminalView>(app, window_id)?;
    app.read(|ctx| {
        let view = terminal.as_ref(ctx);
        if view.is_long_running() {
            return None;
        }
        let session = view.sessions(ctx).get(view.active_block_session_id()?)?;
        let served = ::remote_server::manager::RemoteServerManager::as_ref(ctx)
            .client_for_session(session.id())
            .is_some();
        Some((
            session.clone(),
            ::remote_server::nested::hop(session.id()),
            served,
        ))
    })
}

/// The toolbar's open zmx list is that of the further host, or else of the host of the tab,
/// and was read over the connection to it.
fn wait_for_zmx_list_of(further: bool) -> TestStep {
    let label = if further {
        "The zmx sessions listed are the further host's"
    } else {
        "The zmx sessions listed are the first host's"
    };
    TestStep::new(label)
        .set_timeout(Duration::from_secs(60))
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("the list was read on its host", move |app, window_id| {
            let toolbar = first_view::<SshSessionToolbar>(app, window_id);
            let seen = app.read(|ctx| {
                let host = toolbar?.as_ref(ctx).zmx_host_for_test(ctx)?;
                let state = ZmxSessions::as_ref(ctx).state(&host)?;
                let listing = (!state.refreshing).then(|| state.listing.clone())?;
                Some((host.further_login().is_some(), listing))
            });
            // The host may have no zmx: that it said so shows the command reached it.
            let reached = match &seen {
                Some((is_further, ZmxListing::Loaded(_))) => *is_further == further,
                Some((is_further, ZmxListing::Failed(error))) => {
                    *is_further == further && *error == crate::t!("ssh-profiles-zmx-not-installed")
                }
                _ => false,
            };
            async_assert!(
                reached,
                "Expected the list of the further host ({further}), found {seen:?}"
            )
        })
}

/// The user a command run through the further host's extension reported.
static NESTED_HOP_USER: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// The session of the first hop, to see the prompt come back to it.
static FIRST_HOP_SESSION: std::sync::Mutex<Option<warp_core::SessionId>> =
    std::sync::Mutex::new(None);

/// An `ssh` typed in the shell of an SSH session that the ssh extension serves: the new
/// session gets an extension of its own through the first one's, a command runs through
/// it, and after `exit` the prompt is the first session's again, still served. The toolbar's
/// zmx sessions are those of the host the shell is on.
pub fn typed_nested_ssh_steps(tag: &str) -> Vec<TestStep> {
    let login_user = std::env::var("USER").unwrap_or_default();
    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.push(wait_for_warpified_remote_shell());
    steps.push(
        TestStep::new("The ssh extension serves the first hop")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the first hop is served", |app, window_id| {
                let at_prompt = session_at_prompt(app, window_id);
                let served = matches!(&at_prompt, Some((_, None, true)));
                if let Some((session, ..)) = at_prompt.filter(|_| served) {
                    *FIRST_HOP_SESSION.lock().expect("the session's lock") = Some(session.id());
                }
                async_assert!(served, "Expected the ssh extension to serve the first hop")
            }),
    );
    steps.push(shot(tag, "nested-01-first-hop"));
    steps.extend([
        toolbar("Open the zmx sessions", SshSessionToolbarAction::ToggleZmx),
        wait_for_zmx_list_of(false),
        toolbar("Close the zmx sessions", SshSessionToolbarAction::CloseZmx),
    ]);

    let second_hop = typed_command("", "");
    steps.push(
        TestStep::new("Type the ssh again, in the remote shell")
            .with_action(move |app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| {
                        view.execute_command_or_set_pending(&second_hop, ctx);
                    });
                }
            })
            .set_post_step_pause(Duration::from_secs(2)),
    );
    steps.push(
        TestStep::new("The further host gets the ssh extension through the first")
            .set_timeout(Duration::from_secs(90))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the second hop is served", |app, window_id| {
                let first = *FIRST_HOP_SESSION.lock().expect("the session's lock");
                let at_prompt = session_at_prompt(app, window_id);
                let seen = at_prompt
                    .as_ref()
                    .map(|(session, hop, served)| (session.id(), hop.clone(), *served));
                let served = at_prompt.is_some_and(|(session, hop, served)| {
                    served
                        && Some(session.id()) != first
                        && hop.is_some_and(|hop| !hop.blocked && hop.path.len() == 2)
                });
                async_assert!(
                    served,
                    "Expected a session behind {first:?} that the ssh extension serves, found {seen:?}"
                )
            })
            .set_post_step_pause(Duration::from_secs(1)),
    );
    steps.push(
        TestStep::new("Run a command through the further host's extension")
            .set_timeout(Duration::from_secs(20))
            .set_on_failure_handler("print the logs", print_logs)
            .with_action(|app, window_id, _| {
                let Some((session, Some(_), true)) = session_at_prompt(app, window_id) else {
                    return;
                };
                std::thread::spawn(move || {
                    let output =
                        futures::executor::block_on(session.execute_command("id -un", None, None));
                    let user = output
                        .ok()
                        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
                    *NESTED_HOP_USER.lock().expect("the user's lock") = user;
                });
            })
            .add_named_assertion("the command ran on the host", move |_, _| {
                let user = NESTED_HOP_USER.lock().expect("the user's lock").clone();
                async_assert!(
                    user.as_deref() == Some(login_user.as_str()),
                    "Expected the command to run as {login_user}, found {user:?}"
                )
            }),
    );
    steps.extend(complete_a_name_steps(tag, "nested-02-second-hop"));
    // The list stays open while the user leaves the further host.
    steps.extend([
        toolbar("Open the zmx sessions", SshSessionToolbarAction::ToggleZmx),
        wait_for_zmx_list_of(true),
        shot(tag, "nested-04-zmx-sessions-of-second-hop"),
    ]);

    steps.push(
        TestStep::new("Type 'exit' in the further host's shell")
            .with_action(|app, window_id, _| {
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| {
                        view.execute_command_or_set_pending("exit", ctx);
                    });
                }
            })
            .set_post_step_pause(Duration::from_secs(2)),
    );
    steps.push(
        TestStep::new("The prompt is the first hop's again")
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the first hop is still served", |app, window_id| {
                let first = *FIRST_HOP_SESSION.lock().expect("the session's lock");
                let at_prompt = session_at_prompt(app, window_id);
                let seen = at_prompt
                    .as_ref()
                    .map(|(session, hop, served)| (session.id(), hop.clone(), *served));
                let back = at_prompt.is_some_and(|(session, hop, served)| {
                    served && Some(session.id()) == first && hop.is_none()
                });
                async_assert!(
                    back,
                    "Expected the prompt of {first:?}, served by its extension, found {seen:?}"
                )
            }),
    );
    steps.extend([
        wait_for_zmx_list_of(false),
        shot(tag, "nested-05-zmx-sessions-of-first-hop"),
        toolbar("Close the zmx sessions", SshSessionToolbarAction::CloseZmx),
    ]);
    steps.extend(complete_a_name_steps(tag, "nested-03-back"));
    steps
}
