// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The sessions of SSH profiles in terminal tabs: which profile each tab was opened for,
//! and what follows from it while its ssh runs and when it ends. The model listens to the
//! tab's terminal (its output, what is sent into it, the command that ends) and lets
//! [`Session`] decide; it types the login scripts, clears the connection log, reconnects,
//! closes the tab, and forwards ports over the connection's control socket.
//!
//! An `ssh` the user typed into a tab's local shell is followed too ([`TypedSsh`]), so that
//! its tab has the same toolbar. A lost connection runs it again as a profile's would be
//! connected again, back into the zmx session it was in; any other end leaves the tab at its
//! local shell, as any command's does.
//! Where it logs in to the host of exactly one stored profile, as that profile's user, with
//! a password, the saved password answers ssh's first password question.
//!
//! Neither the command of a typed `ssh` nor that of a profile that leaves everything to ssh's
//! own configuration (a host of it, or where a typed `ssh` leads) names a control socket of
//! ZapNG's, so that the user's own sharing of connections holds. The toolbar's commands go
//! over the connection the tab's ssh shares all the same, by the user's configuration or the
//! Warpify wrapper, where there is one, and otherwise over a second connection
//! ([`ToolbarConnection`]), made with the same arguments when one is first needed
//! ([`ensure_master`]) and ended with the session.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_stream::stream;
use instant::Instant;
use warp_core::SessionId;
use warpui::r#async::Timer;
use warpui::{
    AppContext, Entity, EntityId, ModelContext, SingletonEntity, TypedActionView, ViewHandle,
    WeakViewHandle,
};
use zap_ng_ssh_manager::profiles::{
    BackspaceMode, ChangedHostKeyChoice, CommandError, ControlOperation, ForwardedPort, Forwards,
    Launch, LoginOutput, Profile, Session, SessionEffect, SessionEnd, SessionEndBehavior,
    SessionSetup, SessionState, TypedKind, TypedSsh, configured_control_path, control_args,
    is_connection_remark, login_output, master_args, own_control_path, parse_typed_ssh,
    reattach_after_login_line, resolve_destination, ssh_command, typed_password_question,
    typed_password_slot, without_warpify_wrapper, zmx_reattach_line,
};
use zap_ng_ssh_manager::{KeychainSecretStore, SshSecretStore};
use zeroize::Zeroizing;

use super::connection::{login_as, session_command_options};
use super::further_host::{Step, WayToFurtherHost};
use super::zmx_sessions::{ZmxChoice, ZmxRoute};
use super::{SshAskpass, SshAskpassEvent, SshProfileLaunch, SshProfiles};
use crate::terminal::view::TerminalAction;
use crate::terminal::{Event as TerminalEvent, TerminalView, zmx};
use crate::view_components::DismissibleToast;
use crate::workspace::ToastStack;

/// How often a connecting session is looked at to see whether its connection is there.
const OPEN_POLL: Duration = Duration::from_millis(300);
/// How long after a command ended in the tab the tab is looked at again before the session
/// is taken for over, so that a block ending while a remote shell starts is not mistaken
/// for ssh's end.
const END_CONFIRM: Duration = Duration::from_millis(150);
/// When a running command is looked at for an ssh it started, after it started: soon, for
/// an alias or a function that runs ssh at once, then less often.
const SSH_LOOK_DELAYS: [Duration; 4] = [
    Duration::from_millis(250),
    Duration::from_millis(750),
    Duration::from_secs(1),
    Duration::from_secs(2),
];
/// How often a running command is looked at for an ssh after [`SSH_LOOK_DELAYS`].
const SSH_LOOK_INTERVAL: Duration = Duration::from_secs(5);
/// How long an ssh that opens no remote terminal (`-N`, `-T`) runs without asking anything
/// before it is taken for logged in.
const QUIET_LOGIN: Duration = Duration::from_secs(2);
/// How long such an ssh prints nothing more after its last question was answered, or after
/// a remark about the login, before it is taken for logged in: a server may take up to three
/// seconds to say that a password is wrong.
const ANSWERED_LOGIN: Duration = Duration::from_secs(4);
/// How long after a saved password was typed for a typed ssh ZapNG's own password menu
/// stays away: ssh's next question, after a wrong password, comes later.
const TYPED_PASSWORD_QUIET: Duration = Duration::from_secs(1);
/// How often, and for how long, an ssh to be ended is looked for while the local shell may
/// not have started it yet.
const END_SSH_LOOK: Duration = Duration::from_millis(100);
const END_SSH_WITHIN: Duration = Duration::from_secs(10);
/// When the terminal is looked at, after a shell came to its front, for the prompt at which the
/// next line on the way to a further host runs: a shell gets to it at once or after its start-up
/// files.
const FURTHER_HOST_LOOKS: [Duration; 4] = [
    Duration::from_millis(200),
    Duration::from_millis(800),
    Duration::from_secs(2),
    Duration::from_secs(5),
];
/// How often the wait for the next attempt to connect again is shown anew.
const RETRY_TICK: Duration = Duration::from_secs(1);

/// What a connection attempt types and what its tab needs to know about it.
#[derive(Clone, Debug, PartialEq)]
pub struct SshConnection {
    /// The ssh command, as a line for the tab's shell.
    pub line: String,
    /// The profile's name.
    pub name: String,
    pub host: String,
    pub port: u16,
    /// Who it logs in as; `None` leaves it to ssh.
    pub user: Option<String>,
    /// The socket at which the connection takes commands while it runs; where the command
    /// names none, that of the connection the toolbar's commands go over.
    pub control_path: String,
    /// Whether further tabs of the profile go over the same connection.
    pub shares_connection: bool,
    /// The tab's title, when the profile fixes it.
    pub title: Option<String>,
    pub setup: SessionSetup,
    pub backspace: BackspaceMode,
    /// The ports the profile forwards from the start.
    pub forwards: Vec<ForwardedPort>,
    /// The arguments of the ssh, where its own configuration says where it leads and how
    /// its connection is shared: for a host of the user's ssh configuration, and for where a
    /// typed ssh leads.
    pub configured_args: Option<Vec<String>>,
}

impl SshConnection {
    /// The session's address as the toolbar shows it.
    pub fn address(&self) -> String {
        match &self.user {
            Some(user) => format!("{user}@{}:{}", self.host, self.port),
            None => format!("{}:{}", self.host, self.port),
        }
    }
}

/// Builds the connection to `profile` with the defaults as they are now, logging in as
/// `asked_user` when the user was asked for a name.
pub fn prepare_connection(
    profile: &Profile,
    asked_user: Option<&str>,
    app: &AppContext,
) -> Result<(SshConnection, Launch), CommandError> {
    let profiles = SshProfiles::as_ref(app);
    let document = profiles.document();
    let resolved = document.resolve(profile);
    let user = login_as(&resolved, asked_user);
    // Sessions of one profile share a connection when the profile says so: ssh makes the
    // first one the shared connection at its socket. A profile that does not share still
    // gets a socket, of this connection alone, through which ports are forwarded live.
    // Where the command is left to ssh's own configuration it names neither, and the socket
    // is that of the toolbar's own connection.
    let shares_connection = resolved.settings.reuse_session && resolved.openssh_alias.is_none();
    let (options, socket) = session_command_options(
        document,
        &resolved,
        user.as_deref(),
        &uuid::Uuid::new_v4().to_string(),
    );
    let mut command = ssh_command(
        document,
        profiles.builtins(),
        &resolved,
        user.clone(),
        &options,
    )?;
    let mut launch = Launch::new(document, &resolved, user.as_deref().unwrap_or_default());
    launch.ssh_args = command.args.clone();
    // The terminal type is for ssh alone, not for the local shell it is typed into.
    command
        .env
        .retain(|(name, value)| name != "TERM" || value != "xterm-256color");
    let connection = SshConnection {
        line: command.shell_line(),
        name: resolved.name.clone(),
        host: resolved.settings.host.clone(),
        port: resolved.settings.port,
        user,
        control_path: socket,
        shares_connection,
        title: resolved
            .settings
            .disable_dynamic_title
            .then(|| resolved.name.clone())
            .filter(|name| !name.is_empty()),
        setup: SessionSetup::of(&resolved.settings),
        backspace: resolved.settings.backspace,
        forwards: resolved.settings.forwarded_ports.clone(),
        configured_args: resolved
            .openssh_alias
            .is_some()
            .then(|| launch.ssh_args.clone()),
    };
    Ok((connection, launch))
}

/// What the backspace key sends: `replacement` in place of a lone DEL, when a profile's
/// session sets one.
pub fn backspace_bytes(
    replacement: Option<&'static [u8]>,
    bytes: Cow<'static, [u8]>,
) -> Cow<'static, [u8]> {
    match replacement {
        Some(replacement) if *bytes == b"\x7f"[..] => Cow::Borrowed(replacement),
        _ => bytes,
    }
}

/// What the terminal is told to send for backspace under `mode`: nothing to replace when
/// the key is passed through.
pub fn backspace_replacement(mode: BackspaceMode) -> Option<&'static [u8]> {
    (mode != BackspaceMode::Backspace).then(|| mode.bytes())
}

/// A control socket's path as the file system has it: ssh reads a leading `~` as the home
/// directory.
pub(super) fn socket_file(control_path: &str) -> PathBuf {
    match (control_path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(control_path),
    }
}

/// Runs ssh with `args` and says whether it succeeded. It never reads the terminal.
fn run_ssh(args: &[String]) -> bool {
    command::blocking::Command::new("ssh")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Whether a connection listens at `control_path`.
fn connection_is_live(control_path: &str) -> bool {
    socket_file(control_path).exists()
        && run_ssh(&control_args(control_path, ControlOperation::Check, None))
}

/// What ssh's configuration says of the command with the arguments `args`, as `ssh -G` prints
/// it; it connects to nothing.
fn ssh_configuration(args: &[String]) -> Option<String> {
    command::blocking::Command::new("ssh")
        .arg("-G")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The socket of the live connection that the ssh started with `args` shares though its
/// command names none: the one the Warpify wrapper gave it, where it runs in the terminal
/// `fd`, or the one of the user's own ssh configuration.
fn shared_socket(fd: Option<i32>, args: &[String]) -> Option<String> {
    let of_wrapper = fd
        .and_then(super::foreground::foreground_ssh_args)
        .and_then(|args| without_warpify_wrapper(&args).control_path);
    of_wrapper
        .or_else(|| configured_control_path(&ssh_configuration(args)?))
        .filter(|path| connection_is_live(path))
}

/// Whether the control socket at `path` is one the Warpify wrapper makes for a tab's ssh, by
/// the number of the shell's session, and not one of the user's.
fn is_of_wrapper(path: &str) -> bool {
    let path = socket_file(path);
    let directory = socket_file(&warp_terminal::local_tty::shell::ssh_socket_dir());
    let name = path.file_name().and_then(|name| name.to_str());
    path.parent() == Some(directory.as_path())
        && name.is_some_and(|name| name.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Makes sure a connection made with the arguments `args` listens at
/// `control_path`, making one when none does; `env` carries ZapNG's dialogs for what ssh
/// asks. Blocks until it has logged in, and says why it could not.
pub fn ensure_master(
    control_path: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<(), String> {
    if connection_is_live(control_path) {
        return Ok(());
    }
    // ssh goes into the background once logged in and keeps its standard error: a pipe
    // would never be closed, so it writes into a file read once ssh has come back.
    let errors = tempfile::NamedTempFile::new().map_err(|error| error.to_string())?;
    let stderr = errors.reopen().map_err(|error| error.to_string())?;
    let status = command::blocking::Command::new("ssh")
        .args(master_args(control_path, args))
        .envs(env.iter().cloned())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .status()
        .map_err(|error| error.to_string())?;
    if status.success() && connection_is_live(control_path) {
        return Ok(());
    }
    let output = std::fs::read_to_string(errors.path()).unwrap_or_default();
    Err(output
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !is_connection_remark(line))
        .map(str::to_owned)
        .unwrap_or_else(|| crate::t!("ssh-profiles-zmx-command-failed")))
}

/// Ends the connection at `control_path`, in the background.
fn exit_master(control_path: String) {
    std::thread::spawn(move || {
        if socket_file(&control_path).exists() {
            run_ssh(&control_args(&control_path, ControlOperation::Exit, None));
        }
    });
}

/// Has the connection at `control_path` stop forwarding each of `forwards`.
fn cancel_forwards(control_path: &str, forwards: &Forwards) {
    if !socket_file(control_path).exists() {
        return;
    }
    for forward in forwards.active() {
        let operation = ControlOperation::Cancel;
        run_ssh(&control_args(control_path, operation, Some(forward)));
    }
}

pub(super) type SshEnvironment = Vec<(String, String)>;

/// The connection of the toolbar's own beside that of the tab's ssh, whose command names no
/// control socket: it is made when a command first needs it, and ends with the session.
struct ToolbarConnection {
    /// Where it listens once made.
    socket: String,
    /// The arguments it is made with, those of the tab's ssh.
    args: Vec<String>,
    /// The environment that shows its questions in ZapNG's dialogs, and their token, once
    /// it was first needed.
    env: Option<(SshEnvironment, Option<String>)>,
}

impl ToolbarConnection {
    /// The one beside `connection`, which has the socket for it; `None` where the command of
    /// the tab's ssh names its own.
    fn beside(connection: &SshConnection) -> Option<Self> {
        Some(Self {
            socket: connection.control_path.clone(),
            args: connection.configured_args.clone()?,
            env: None,
        })
    }

    /// Ends the connection and what it still asks.
    fn end(&mut self, ctx: &mut ModelContext<SshSessions>) {
        exit_master(self.socket.clone());
        if let Some((_, Some(token))) = self.env.take() {
            SshAskpass::handle(ctx).update(ctx, |askpass, ctx| askpass.end_launch(&token, ctx));
        }
    }
}

/// Whose connection listens at a session's control socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SocketOwner {
    /// The tab's: its ssh was started with the socket, by its command or the wrapper.
    Tab,
    /// The toolbar's own, which says nothing of the tab's ssh.
    Toolbar,
    /// The user's: the tab's ssh shares it by ssh's configuration, and other programs may.
    /// It is never ended from here, and keeps no port added from here.
    User,
}

/// What is known of an `ssh` typed into the tab.
struct Typed {
    ssh: TypedSsh,
    /// When it was seen to start: an ssh that opens no remote terminal is taken for logged
    /// in only once it has run a while without asking anything.
    started: Instant,
    /// What ssh printed since it started, while the session is not yet seen to be open.
    output: Vec<u8>,
    /// When it last printed something in that time.
    last_output: Instant,
    password: TypedPasswordFill,
}

impl Typed {
    /// Notes what ssh printed, keeping the end of it.
    fn push_output(&mut self, bytes: &[u8]) {
        self.output.extend_from_slice(bytes);
        self.last_output = Instant::now();
        if self.output.len() > TYPED_OUTPUT_KEPT {
            let excess = self.output.len() - TYPED_OUTPUT_KEPT;
            self.output.drain(..excess);
        }
    }
}

/// The saved password of a typed ssh, which answers its first password question once.
#[derive(Default)]
enum TypedPasswordFill {
    /// No profile has one for it, it was not found, or it is no longer wanted.
    #[default]
    None,
    /// Being read from the keychain.
    Loading,
    /// Read, waiting for ssh's question: the password, and the host of its profile.
    Ready(Zeroizing<String>, String),
    /// Typed at this moment.
    Sent(Instant),
}

/// What a session that is not yet seen to be open keeps of its output, to tell a prompt.
const TYPED_OUTPUT_KEPT: usize = 512;

/// Whose the control socket of a session is as it starts, `toolbar` being the toolbar's own
/// connection beside it.
fn owner_beside(toolbar: &Option<ToolbarConnection>) -> SocketOwner {
    match toolbar {
        Some(_) => SocketOwner::Toolbar,
        None => SocketOwner::Tab,
    }
}

/// The session of an SSH profile in one terminal.
pub struct TrackedSession {
    /// Whether the session types what the profile types after login. A pane split from a
    /// session does not: it opens a shell next to the one it was split from.
    types_after_login: bool,
    connection: SshConnection,
    /// Whose the connection at the connection's control path is.
    socket_owner: SocketOwner,
    /// The toolbar's own connection, where the tab's ssh names no socket.
    toolbar: Option<ToolbarConnection>,
    /// The token under which the tab's ssh puts its questions.
    askpass_token: Option<String>,
    session: Session,
    terminal: WeakViewHandle<TerminalView>,
    /// Counts the connection attempts, so that what was scheduled for an earlier one stops.
    attempt: u64,
    /// The question about a changed host key the user is being asked for this session.
    asked_host_key: Option<u64>,
    confirming_end: bool,
    /// The status of the last command that ended in the tab's local shell: ssh's, once it
    /// has ended.
    exit_status: Option<i32>,
    /// When the next attempt to connect again starts, while the session waits for it.
    retry_at: Option<Instant>,
    /// The zmx session of the host the connection is attached to, by the full name zmx
    /// reports: a connection made again attaches to it again. It is forgotten when the user
    /// leaves it. One attached to on a further host, or as another user, is none of them.
    zmx_session: Option<String>,
    /// The way to a zmx session of a further host that the tab was opened for, until it is
    /// there.
    way_to_further_host: Option<WayToFurtherHost>,
    /// The `ssh` the user typed, when the session is one and not a profile's.
    typed: Option<Typed>,
}

impl TrackedSession {
    pub fn connection(&self) -> &SshConnection {
        &self.connection
    }

    /// A name for this connection that stays while the session lives, whichever socket its
    /// commands go over.
    pub fn connection_key(&self) -> &str {
        match &self.toolbar {
            Some(toolbar) => &toolbar.socket,
            None => &self.connection.control_path,
        }
    }

    /// Whether `forward` can be stopped while the session goes on. One the tab's ssh made by
    /// itself, as ssh's configuration says, ends only with that ssh where it takes no
    /// commands.
    pub fn can_stop_forward(&self, forward: &ForwardedPort) -> bool {
        self.socket_owner != SocketOwner::Toolbar
            || !Forwards::new(&self.connection.forwards).contains(forward)
    }

    pub fn state(&self) -> SessionState {
        self.session.state()
    }

    /// Whether ssh runs, connected or not yet.
    pub fn is_running(&self) -> bool {
        self.session.is_running()
    }

    pub fn offers_reconnect(&self) -> bool {
        self.session.offers_reconnect()
    }

    /// The line that is still to be typed once the remote shell's prompt shows.
    #[cfg(any(test, feature = "integration_tests"))]
    pub fn untyped_after_login(&self) -> Option<&str> {
        self.session.untyped_after_login()
    }

    pub fn end(&self) -> Option<&SessionEnd> {
        self.session.end()
    }

    /// The attempt to connect again after the connection was lost, while they go on.
    pub fn retry(&self) -> Option<u32> {
        self.session.retry()
    }

    /// How long until the next attempt to connect again, while the session waits for it.
    pub fn retry_in(&self) -> Option<Duration> {
        self.retry_at
            .map(|at| at.saturating_duration_since(Instant::now()))
    }

    /// Whether the session waits for its next attempt to connect again: the keys typed in
    /// the tab are for it then, not for the local shell.
    pub fn waits_for_retry(&self) -> bool {
        self.session.retry().is_some() && !self.session.is_running()
    }

    /// The zmx session the connection is attached to, by its full name.
    pub fn zmx_session(&self) -> Option<&str> {
        self.zmx_session.as_deref()
    }

    /// Whether the toolbar's commands may still go over a connection the tab's ssh is found to
    /// share: not once the toolbar's own was asked for.
    fn may_take_shared_socket(&self) -> bool {
        self.socket_owner == SocketOwner::Toolbar
            && self
                .toolbar
                .as_ref()
                .is_some_and(|toolbar| toolbar.env.is_none())
    }

    /// The `ssh` the user typed, when the session is one.
    pub fn typed_ssh(&self) -> Option<&TypedSsh> {
        self.typed.as_ref().map(|typed| &typed.ssh)
    }

    /// Whether the session is an `ssh` the user typed, not a profile's.
    pub fn is_typed(&self) -> bool {
        self.typed.is_some()
    }

    /// What the ssh the user ran gives them, for a session that is not a profile's.
    pub fn typed_kind(&self) -> Option<TypedKind> {
        self.typed.as_ref().map(|typed| typed.ssh.kind)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshSessionsEvent {
    /// The session in this terminal changed: its state, or the ports its connection
    /// forwards.
    Changed(EntityId),
    /// The user chose this zmx session in the menu of the terminal itself. The terminal's
    /// toolbar gets them into it, by the one rule for both lists.
    ZmxSwitchAsked(EntityId, ZmxChoice),
    /// The terminal's own menu was asked to detach the terminal's client from its zmx
    /// session.
    ZmxDetachAsked(EntityId),
    /// The terminal's own menu lists the zmx sessions of the host its session is on. Only
    /// where the flag is set may a connection be opened for it.
    ZmxSessionsAsked(EntityId, bool),
    /// Another shell may have the terminal now, on another host than before.
    ShellMayHaveChanged(EntityId),
}

#[derive(Default)]
pub struct SshSessions {
    sessions: HashMap<EntityId, TrackedSession>,
    /// The ports each live connection forwards, by its control socket.
    forwards: HashMap<String, Forwards>,
    /// Those of them that were added to a connection of the user's own, by its socket: they
    /// are taken off it once no session uses it.
    added_to_users: HashMap<String, Forwards>,
    /// The watch for an ssh in each terminal's running command, by the number of the
    /// command it watches: a later command replaces it.
    ssh_watches: HashMap<EntityId, u64>,
}

impl Entity for SshSessions {
    type Event = SshSessionsEvent;
}

impl SingletonEntity for SshSessions {}

impl SshSessions {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        ctx.subscribe_to_model(&SshAskpass::handle(ctx), |me, _, event, ctx| {
            if let SshAskpassEvent::ChangedHostKeyAnswered {
                id, choice, error, ..
            } = event
            {
                // After an accepting choice the known key is gone, and ssh's question
                // about the new one is answered as the user chose.
                let reconnects = *choice != ChangedHostKeyChoice::Disconnect && error.is_none();
                me.on_host_key_answered(*id, reconnects, ctx);
            }
        });
        Self::default()
    }

    /// The session of the profile that runs in the terminal `id`.
    pub fn session(&self, id: EntityId) -> Option<&TrackedSession> {
        self.sessions.get(&id)
    }

    /// The profile the terminal `id` was launched with, as it is now: the terminal keeps
    /// the launch, and this model only what its session is doing. `None` once a stored
    /// profile was deleted.
    pub fn profile(&self, id: EntityId, ctx: &AppContext) -> Option<Profile> {
        if let Some(typed) = self
            .sessions
            .get(&id)
            .and_then(|tracked| tracked.typed.as_ref())
        {
            return Some(typed.ssh.profile());
        }
        self.launch(id, ctx)?.profile(SshProfiles::as_ref(ctx))
    }

    /// The launch the terminal `id` remembers.
    fn launch(&self, id: EntityId, ctx: &AppContext) -> Option<SshProfileLaunch> {
        self.terminal_view(id, ctx)?
            .read(ctx, |view, _| view.launched_ssh_profile().cloned())
    }

    /// The ports the connection of the terminal `id` forwards.
    pub fn forwards(&self, id: EntityId) -> &[ForwardedPort] {
        self.sessions
            .get(&id)
            .and_then(|tracked| self.forwards.get(&tracked.connection.control_path))
            .map(Forwards::active)
            .unwrap_or_default()
    }

    /// The terminals whose connection forwards ports, each with its connection's name and
    /// the ports, in no particular order.
    pub fn terminals_with_forwards(&self) -> Vec<(EntityId, String, Vec<ForwardedPort>)> {
        let mut terminals: Vec<_> = self
            .sessions
            .iter()
            .filter_map(|(id, tracked)| {
                let forwards = self.forwards(*id);
                (!forwards.is_empty())
                    .then(|| (*id, tracked.connection.name.clone(), forwards.to_vec()))
            })
            .collect();
        terminals.sort_by_key(|(id, _, _)| *id);
        terminals
    }

    /// Follows `terminal`, which is about to run `connection`, from here on.
    /// `askpass_token` is the token under which the tab's ssh puts its questions to the
    /// application. Without `types_after_login` the session leaves out what the profile
    /// types after login, also when it is connected again.
    pub fn track(
        &mut self,
        terminal: &ViewHandle<TerminalView>,
        mut connection: SshConnection,
        askpass_token: Option<String>,
        types_after_login: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        if !types_after_login {
            connection.setup.after_login = None;
        }
        let toolbar = ToolbarConnection::beside(&connection);
        let tracked = TrackedSession {
            types_after_login,
            session: Session::new(connection.setup.clone()),
            connection,
            socket_owner: owner_beside(&toolbar),
            toolbar,
            askpass_token,
            terminal: terminal.downgrade(),
            attempt: 0,
            asked_host_key: None,
            confirming_end: false,
            exit_status: None,
            retry_at: None,
            zmx_session: None,
            way_to_further_host: None,
            typed: None,
        };
        self.watch(terminal, tracked, ctx);
        self.look_up_destination(terminal.id(), ctx);
    }

    /// Watches the command that just started in `terminal`, whose pseudo-terminal is `fd`,
    /// for an ssh in its foreground job while it runs, and follows the first one that is a
    /// session of the user's ([`parse_typed_ssh`]). The command may start it at once (a line
    /// that only names an alias or a function) or later (a script). A command started later
    /// in the terminal ends the watch.
    pub fn watch_for_ssh(
        &mut self,
        terminal: WeakViewHandle<TerminalView>,
        fd: i32,
        ctx: &mut ModelContext<Self>,
    ) {
        let id = terminal.id();
        let generation = self.ssh_watches.entry(id).or_default();
        *generation += 1;
        let generation = *generation;
        self.look_for_ssh(terminal, fd, generation, 0, ctx);
    }

    fn look_for_ssh(
        &mut self,
        terminal: WeakViewHandle<TerminalView>,
        fd: i32,
        generation: u64,
        look: usize,
        ctx: &mut ModelContext<Self>,
    ) {
        let delay = SSH_LOOK_DELAYS
            .get(look)
            .copied()
            .unwrap_or(SSH_LOOK_INTERVAL);
        let _ = ctx.spawn(
            async move {
                Timer::after(delay).await;
                tokio::task::spawn_blocking(move || super::foreground::foreground_ssh_args(fd))
                    .await
                    .ok()
                    .flatten()
            },
            move |me, args, ctx| {
                let id = terminal.id();
                log::debug!(
                    "ssh profiles: look {look} at the running command found an ssh: {}",
                    args.is_some()
                );
                if me.ssh_watches.get(&id) != Some(&generation) {
                    return;
                }
                let Some(view) = terminal.upgrade(ctx) else {
                    return;
                };
                if me
                    .sessions
                    .get(&id)
                    .is_some_and(|tracked| tracked.session.is_running())
                {
                    return;
                }
                let (is_local, runs) = view.read(ctx, |view, ctx| {
                    (
                        view.active_session_is_local(ctx) == Some(true),
                        view.runs_command(),
                    )
                });
                // The command may not be seen to run yet at the first looks.
                if !is_local || (!runs && look >= SSH_LOOK_DELAYS.len()) {
                    return;
                }
                let found = args.and_then(|args| {
                    let unwrapped = without_warpify_wrapper(&args);
                    let mut tokens = vec!["ssh".to_string()];
                    tokens.extend(unwrapped.args);
                    let line = shell_words::join(&tokens);
                    parse_typed_ssh(&line, &tokens).map(|typed| (typed, unwrapped.control_path))
                });
                match found {
                    Some((typed, control_path)) => {
                        log::info!("ssh profiles: the running command started an ssh");
                        me.ssh_watches.remove(&id);
                        me.adopt_typed_with(&view, typed, control_path, ctx);
                    }
                    None => me.look_for_ssh(terminal, fd, generation, look + 1, ctx),
                }
            },
        );
    }

    /// [`Self::adopt_typed`] once `terminal`, which is being updated now, can be read: its
    /// view calls this as the command starts.
    pub fn adopt_typed_later(
        &mut self,
        terminal: WeakViewHandle<TerminalView>,
        typed: TypedSsh,
        ctx: &mut ModelContext<Self>,
    ) {
        let _ = ctx.spawn(async {}, move |me, _, ctx| {
            if let Some(terminal) = terminal.upgrade(ctx) {
                me.adopt_typed(&terminal, typed, ctx);
            }
        });
    }

    /// Follows `terminal` in which the user just ran `typed`, from here on.
    pub fn adopt_typed(
        &mut self,
        terminal: &ViewHandle<TerminalView>,
        typed: TypedSsh,
        ctx: &mut ModelContext<Self>,
    ) {
        self.adopt_typed_with(terminal, typed, None, ctx);
        // The Warpify wrapper runs the ssh with a control socket of its own, which the
        // toolbar can use in place of a connection of its own: nothing is asked again.
        if let Some(fd) = terminal.read(ctx, |view, _| view.pty_fd()) {
            self.learn_wrapper_socket(terminal.id(), fd, 0, ctx);
        }
    }

    /// Takes the control socket the Warpify wrapper gave the typed ssh of the terminal `id`
    /// for the toolbar's, once the ssh runs, unless the toolbar made a connection already.
    fn learn_wrapper_socket(
        &mut self,
        id: EntityId,
        fd: i32,
        look: usize,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(delay) = SSH_LOOK_DELAYS.get(look).copied() else {
            return;
        };
        let _ = ctx.spawn(
            async move {
                Timer::after(delay).await;
                tokio::task::spawn_blocking(move || super::foreground::foreground_ssh_args(fd))
                    .await
                    .ok()
                    .flatten()
            },
            move |me, args, ctx| {
                let Some(tracked) = me.sessions.get(&id) else {
                    return;
                };
                if !tracked.is_typed()
                    || !tracked.session.is_running()
                    || !tracked.may_take_shared_socket()
                {
                    return;
                }
                match args.and_then(|args| without_warpify_wrapper(&args).control_path) {
                    Some(socket) => me.use_socket(id, socket, ctx),
                    None => me.learn_wrapper_socket(id, fd, look + 1, ctx),
                }
            },
        );
    }

    /// Looks whether the ssh of the terminal `id`, which has just logged in and whose command
    /// names no control socket, shares a connection all the same: the toolbar's commands go
    /// over it then, and nothing is asked for them.
    fn look_for_shared_connection(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get(&id) else {
            return;
        };
        let Some(toolbar) = &tracked.toolbar else {
            return;
        };
        if !tracked.may_take_shared_socket() {
            return;
        }
        let args = toolbar.args.clone();
        let attempt = tracked.attempt;
        let fd = self
            .terminal_view(id, ctx)
            .and_then(|terminal| terminal.read(ctx, |view, _| view.pty_fd()));
        let _ = ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || shared_socket(fd, &args))
                    .await
                    .ok()
                    .flatten()
            },
            move |me, socket, ctx| {
                let is_current = me.sessions.get(&id).is_some_and(|tracked| {
                    tracked.attempt == attempt
                        && tracked.session.state() == SessionState::Open
                        && tracked.may_take_shared_socket()
                });
                if let (true, Some(socket)) = (is_current, socket) {
                    me.use_socket(id, socket, ctx);
                }
            },
        );
    }

    /// Has the toolbar's commands for the terminal `id` go over the connection at `socket`
    /// from now on: its own, or one the tab's ssh shares.
    fn use_socket(&mut self, id: EntityId, socket: String, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        tracked.socket_owner = match &tracked.toolbar {
            Some(toolbar) if toolbar.socket == socket => SocketOwner::Toolbar,
            _ if is_of_wrapper(&socket) => SocketOwner::Tab,
            _ => SocketOwner::User,
        };
        let is_open = tracked.session.state() == SessionState::Open;
        let configured = tracked.connection.forwards.clone();
        let before = std::mem::replace(&mut tracked.connection.control_path, socket.clone());
        self.drop_unused_forwards(&before);
        if is_open {
            let forwards = self.forwards.entry(socket).or_default();
            for forward in configured {
                forwards.add(forward);
            }
        }
        ctx.emit(SshSessionsEvent::Changed(id));
    }

    /// Goes back to the toolbar's own connection once the ssh of the terminal `id` has ended:
    /// the user's connection may be there before that ssh has logged in again.
    fn leave_users_connection(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let own = self.sessions.get(&id).and_then(|tracked| {
            let toolbar = tracked.toolbar.as_ref()?;
            (tracked.socket_owner == SocketOwner::User).then(|| toolbar.socket.clone())
        });
        if let Some(own) = own {
            self.use_socket(id, own, ctx);
        }
    }

    /// Goes back to the toolbar's own connection where the one the ssh of the terminal `id`
    /// shared is gone, though that ssh runs on.
    fn leave_gone_connection(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let own = self.sessions.get(&id).and_then(|tracked| {
            let toolbar = tracked.toolbar.as_ref()?;
            let is_gone = tracked.socket_owner != SocketOwner::Toolbar
                && !socket_file(&tracked.connection.control_path).exists();
            is_gone.then(|| toolbar.socket.clone())
        });
        if let Some(own) = own {
            self.use_socket(id, own, ctx);
        }
    }

    /// Follows `terminal`, which runs `typed`, from here on; `wrapper_socket` is the control
    /// socket the Warpify wrapper gave that ssh, if it did.
    fn adopt_typed_with(
        &mut self,
        terminal: &ViewHandle<TerminalView>,
        typed: TypedSsh,
        wrapper_socket: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) {
        let id = terminal.id();
        self.ssh_watches.remove(&id);
        if let Some(tracked) = self.sessions.get(&id) {
            if tracked.session.is_running() {
                return;
            }
            // The tab's last session is over: the new one takes its place.
            if let Some(old) = self.sessions.remove(&id) {
                self.end_tracked(old, ctx);
            }
        }
        // A lost connection is made again; any other end is the command's own.
        let setup = SessionSetup {
            behavior: SessionEndBehavior::Auto,
            interrupt_ends_ssh: matches!(
                typed.kind,
                TypedKind::ForwardsOnly | TypedKind::NoTerminal
            ),
            ..Default::default()
        };
        let control_path = own_control_path(
            &warp_terminal::local_tty::shell::ssh_socket_dir(),
            &uuid::Uuid::new_v4().to_string(),
        );
        let connection = SshConnection {
            line: typed.line.clone(),
            name: typed.destination.clone(),
            host: typed.host.clone(),
            port: typed.port.unwrap_or(22),
            user: typed.user.clone(),
            control_path,
            shares_connection: false,
            title: None,
            setup: setup.clone(),
            backspace: BackspaceMode::default(),
            forwards: Vec::new(),
            configured_args: Some(typed.connection_args()),
        };
        let mut session = Session::new(setup);
        // The command already runs: this is its start.
        session.command_started();
        let toolbar = ToolbarConnection::beside(&connection);
        let tracked = TrackedSession {
            types_after_login: false,
            session,
            connection,
            socket_owner: owner_beside(&toolbar),
            toolbar,
            askpass_token: None,
            terminal: terminal.downgrade(),
            attempt: 1,
            asked_host_key: None,
            confirming_end: false,
            exit_status: None,
            retry_at: None,
            zmx_session: None,
            way_to_further_host: None,
            typed: Some(Typed {
                ssh: typed,
                started: Instant::now(),
                output: Vec::new(),
                last_output: Instant::now(),
                password: TypedPasswordFill::None,
            }),
        };
        self.watch(terminal, tracked, ctx);
        if let Some(socket) = wrapper_socket {
            self.use_socket(id, socket, ctx);
        }
        // A host that answers at once has ssh ask before the terminal is followed.
        let printed = terminal.read(ctx, |view, _| printed_so_far(view));
        if let Some(typed) = self
            .sessions
            .get_mut(&id)
            .and_then(|tracked| tracked.typed.as_mut())
        {
            typed.push_output(printed.as_bytes());
        }
        self.load_typed_password(id, ctx);
        terminal.update(ctx, |view, ctx| view.ensure_ssh_session_toolbar(ctx));
        self.poll_open(id, 1, ctx);
        self.look_up_destination(id, ctx);
    }

    /// Asks ssh where the connection of the terminal `id` really leads and who logs in there,
    /// where its configuration says so, for the toolbar. It connects to nothing.
    fn look_up_destination(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(args) = self
            .sessions
            .get(&id)
            .and_then(|tracked| tracked.connection.configured_args.clone())
        else {
            return;
        };
        let asked = args.clone();
        let _ = ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || ssh_configuration(&args))
                    .await
                    .ok()
                    .flatten()
            },
            move |me, output, ctx| {
                let Some(output) = output else {
                    return;
                };
                let resolved = resolve_destination(&output);
                let Some(tracked) = me.sessions.get_mut(&id) else {
                    return;
                };
                let connection = &mut tracked.connection;
                if connection.configured_args.as_ref() != Some(&asked) {
                    return;
                }
                if let Some(host) = resolved.host {
                    connection.host = host;
                }
                if resolved.user.is_some() {
                    connection.user = resolved.user;
                }
                if let Some(port) = resolved.port {
                    connection.port = port;
                }
                ctx.emit(SshSessionsEvent::Changed(id));
            },
        );
    }

    /// Follows `terminal`, whose session `tracked` is, listening to its events and output
    /// unless it already does.
    fn watch(
        &mut self,
        terminal: &ViewHandle<TerminalView>,
        tracked: TrackedSession,
        ctx: &mut ModelContext<Self>,
    ) {
        let id = terminal.id();
        let is_new = self.sessions.insert(id, tracked).is_none();
        if is_new {
            ctx.subscribe_to_view(terminal, move |me, terminal, event, ctx| {
                me.on_terminal_event(&terminal, event, ctx);
            });
            if let Some(reads) = terminal.read(ctx, |view, ctx| view.inactive_pty_reads_rx(ctx)) {
                // From here on, not from when the stream is first polled.
                let mut reads = reads.activate();
                let output = stream! {
                    loop {
                        match reads.recv().await {
                            Ok(chunk) => yield chunk,
                            // Output was dropped because it came faster than it was read:
                            // go on with what follows.
                            Err(async_broadcast::RecvError::Overflowed(_)) => {}
                            Err(async_broadcast::RecvError::Closed) => break,
                        }
                    }
                };
                let _ = ctx.spawn_stream_local(
                    output,
                    move |me, chunk, ctx| me.on_output(id, &chunk, ctx),
                    move |me, ctx| me.forget(id, ctx),
                );
            }
        }
        ctx.emit(SshSessionsEvent::Changed(id));
    }

    /// Shows `terminal` as running `connection` with the session open and the profile's
    /// ports forwarded, without starting ssh: nothing follows the terminal's output.
    #[cfg(any(test, feature = "integration_tests"))]
    pub(crate) fn show_open_for_test(
        &mut self,
        terminal: &ViewHandle<TerminalView>,
        connection: SshConnection,
        ctx: &mut ModelContext<Self>,
    ) {
        let id = terminal.id();
        let mut session = Session::new(connection.setup.clone());
        session.command_started();
        let _ = session.opened(Instant::now(), |_| false);
        let forwards = self
            .forwards
            .entry(connection.control_path.clone())
            .or_default();
        for forward in &connection.forwards {
            forwards.add(forward.clone());
        }
        let toolbar = ToolbarConnection::beside(&connection);
        self.sessions.insert(
            id,
            TrackedSession {
                types_after_login: false,
                session,
                connection,
                socket_owner: owner_beside(&toolbar),
                toolbar,
                askpass_token: None,
                terminal: terminal.downgrade(),
                attempt: 0,
                asked_host_key: None,
                confirming_end: false,
                exit_status: None,
                retry_at: None,
                zmx_session: None,
                way_to_further_host: None,
                typed: None,
            },
        );
        ctx.emit(SshSessionsEvent::Changed(id));
    }

    /// Shows the terminal `id` as attached to the zmx session `name`.
    #[cfg(any(test, feature = "integration_tests"))]
    pub(crate) fn show_in_zmx_for_test(
        &mut self,
        id: EntityId,
        name: &str,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(tracked) = self.sessions.get_mut(&id) {
            tracked.zmx_session = Some(name.to_string());
            ctx.emit(SshSessionsEvent::Changed(id));
        }
    }

    /// Shows the terminal `id` as attached to no zmx session, whatever it is in.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn forget_zmx_for_test(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        if let Some(tracked) = self.sessions.get_mut(&id) {
            tracked.zmx_session = None;
            ctx.emit(SshSessionsEvent::Changed(id));
        }
    }

    /// Shows the session of the terminal `id` as ended by its host, the remote shell having
    /// ended, without acting on it.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn show_ended_for_test(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        if let Some(tracked) = self.sessions.get_mut(&id) {
            let _ = tracked.session.ssh_exited(Some(0));
            ctx.emit(SshSessionsEvent::Changed(id));
        }
    }

    /// The terminal `id` is gone.
    fn forget(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.remove(&id) else {
            return;
        };
        self.end_tracked(tracked, ctx);
    }

    /// Ends the connections the toolbars opened of their own, as the program quits, and the
    /// forwards they added to the user's: both stay until they are told to end, and would
    /// outlive the program.
    pub fn end_own_connections_for_quit(&mut self) {
        for toolbar in self
            .sessions
            .values()
            .filter_map(|tracked| tracked.toolbar.as_ref())
        {
            if socket_file(&toolbar.socket).exists() {
                run_ssh(&control_args(&toolbar.socket, ControlOperation::Exit, None));
            }
        }
        for (control_path, forwards) in self.added_to_users.drain() {
            cancel_forwards(&control_path, &forwards);
        }
    }

    /// Lets go of what the session `tracked`, no longer followed, held.
    fn end_tracked(&mut self, mut tracked: TrackedSession, ctx: &mut ModelContext<Self>) {
        if let Some(token) = &tracked.askpass_token {
            SshAskpass::handle(ctx).update(ctx, |askpass, ctx| askpass.end_launch(token, ctx));
        }
        if let Some(toolbar) = &mut tracked.toolbar {
            toolbar.end(ctx);
        }
        self.drop_unused_forwards(&tracked.connection.control_path);
    }

    /// How commands reach the host of the session in the terminal `id` while it is open:
    /// over its control socket, or, where its command names none and it shares no connection,
    /// over one of the toolbar's own, made the first time it is needed.
    pub fn command_route(
        &mut self,
        id: EntityId,
        ctx: &mut ModelContext<Self>,
    ) -> Option<ZmxRoute> {
        if self.sessions.get(&id)?.session.state() != SessionState::Open {
            return None;
        }
        self.leave_gone_connection(id, ctx);
        let tracked = self.sessions.get(&id)?;
        let control_path = tracked.connection.control_path.clone();
        if tracked.socket_owner != SocketOwner::Toolbar {
            return Some(ZmxRoute::Socket(control_path));
        }
        let (args, env) = self.master_setup(id, ctx)?;
        Some(ZmxRoute::Master {
            socket: control_path,
            args,
            env,
        })
    }

    /// The arguments and environment of the toolbar's own connection for the terminal `id`:
    /// its questions are put to the user in ZapNG's dialogs, or, where these
    /// cannot be shown, ssh is to fail rather than ask.
    fn master_setup(
        &mut self,
        id: EntityId,
        ctx: &mut ModelContext<Self>,
    ) -> Option<(Vec<String>, SshEnvironment)> {
        let tracked = self.sessions.get(&id)?;
        let toolbar = tracked.toolbar.as_ref()?;
        let mut args = toolbar.args.clone();
        if let Some((env, _)) = &toolbar.env {
            let env = env.clone();
            if env.is_empty() {
                args.splice(0..0, ["-o".to_string(), "BatchMode=yes".to_string()]);
            }
            return Some((args, env));
        }
        let mut launch = match self.profile(id, ctx) {
            Some(profile) => {
                let document = SshProfiles::as_ref(ctx).document();
                let resolved = document.resolve(&profile);
                Launch::new(document, &resolved, &resolved.settings.user)
            }
            // The host left ssh's configuration meanwhile: nothing is saved for it.
            None => {
                let mut launch = Launch::default();
                launch.profile_name = tracked.connection.name.clone();
                launch
            }
        };
        launch.ssh_args = args.clone();
        let env = SshAskpass::handle(ctx).update(ctx, |askpass, _| askpass.start_launch(launch));
        let token = env
            .iter()
            .find(|(name, _)| name == zap_ng_ssh_manager::profiles::askpass::TOKEN_ENV)
            .map(|(_, token)| token.clone());
        if let Some(toolbar) = self.sessions.get_mut(&id)?.toolbar.as_mut() {
            toolbar.env = Some((env.clone(), token));
        }
        if env.is_empty() {
            args.splice(0..0, ["-o".to_string(), "BatchMode=yes".to_string()]);
        }
        Some((args, env))
    }

    /// Forgets the forwards of the connection at `control_path` once no running session
    /// uses it, and takes those added to one of the user's off it.
    fn drop_unused_forwards(&mut self, control_path: &str) {
        let in_use = self.sessions.values().any(|tracked| {
            tracked.connection.control_path == control_path && tracked.session.is_running()
        });
        if in_use {
            return;
        }
        self.forwards.remove(control_path);
        if let Some(added) = self.added_to_users.remove(control_path) {
            let control_path = control_path.to_string();
            std::thread::spawn(move || cancel_forwards(&control_path, &added));
        }
    }

    /// The terminal `id`, while it lives.
    pub fn terminal_view(
        &self,
        id: EntityId,
        ctx: &AppContext,
    ) -> Option<ViewHandle<TerminalView>> {
        self.sessions.get(&id)?.terminal.upgrade(ctx)
    }

    /// Whether a line can be run in the remote shell of the terminal `id` without disturbing
    /// anything: the shell has ZapNG's input, no command runs or waits to run in it, and the
    /// input is empty. A remote shell without ZapNG's input never counts: what runs in it
    /// is not known here. Nor does a shell entered from the session's own by another ssh,
    /// by sudo or su, or into a container: the line is meant for the session's host and
    /// user. That is the host the terminal's own ssh reached, or the further one whose login
    /// shell's session is `further_login`.
    pub fn is_at_idle_remote_prompt(
        &self,
        id: EntityId,
        further_login: Option<SessionId>,
        ctx: &AppContext,
    ) -> bool {
        self.terminal_view(id, ctx).is_some_and(|terminal| {
            terminal.read(ctx, |view, ctx| {
                view.active_session_is_local(ctx) == Some(false)
                    && !view.zmx_attach_shell_left_host(further_login, ctx)
                    && view.is_shell_at_prompt_on_host(further_login, ctx)
                    && !view.is_long_running()
                    && !view.runs_command()
                    && !view.has_pending_command_or_awaiting_completion(ctx)
                    && view.input().as_ref(ctx).buffer_text(ctx).is_empty()
            })
        })
    }

    /// Whether the remote shell of the terminal `id` has ZapNG's input, so that a command
    /// that ends in it is seen to end.
    pub fn remote_shell_has_input(&self, id: EntityId, ctx: &AppContext) -> bool {
        self.terminal_view(id, ctx).is_some_and(|terminal| {
            terminal.read(ctx, |view, ctx| {
                view.active_session_is_local(ctx) == Some(false)
            })
        })
    }

    /// The login the user gave for the session in the terminal `id`, when its profile asks
    /// for one on every connection.
    pub fn asked_user(&self, id: EntityId, ctx: &AppContext) -> Option<String> {
        if self.sessions.get(&id)?.is_typed() {
            return None;
        }
        self.launch(id, ctx)?.asked_user
    }

    /// Whether the terminal stands at its local shell's prompt with nothing running.
    fn is_at_local_prompt(terminal: &ViewHandle<TerminalView>, ctx: &AppContext) -> bool {
        // The terminal's own foreground says it first: a shell of the host that ZapNG gave its
        // input (one in a zmx session) is still taken for the active session after ssh was cut
        // off under it, since it never ended.
        if let Some(mode) = Self::foreground(terminal, ctx) {
            return !mode.job_in_foreground;
        }
        terminal.read(ctx, |view, ctx| {
            view.active_session_is_local(ctx) == Some(true) && !view.is_long_running()
        })
    }

    /// The mode of the terminal's pseudo-terminal, when it can be read.
    fn foreground(
        terminal: &ViewHandle<TerminalView>,
        ctx: &AppContext,
    ) -> Option<super::foreground::TerminalMode> {
        terminal
            .read(ctx, |view, _| view.pty_fd())
            .and_then(super::foreground::terminal_mode)
    }

    pub(super) fn on_terminal_event(
        &mut self,
        terminal: &ViewHandle<TerminalView>,
        event: &TerminalEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        let id = terminal.id();
        // The input holds the focus at the local shell and takes Esc itself, before the
        // toolbar would see it.
        if matches!(event, TerminalEvent::Escape) {
            if self.takes_escape(id) {
                self.key_pressed(id, ctx);
            }
            return;
        }
        // A block that ends with no job left in front is the local shell's, whatever session
        // the terminal takes for active: its status is ssh's.
        let local_shell_in_front = matches!(event, TerminalEvent::BlockCompleted { .. })
            && Self::foreground(terminal, ctx).is_some_and(|mode| !mode.job_in_foreground);
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        match event {
            TerminalEvent::ExecuteCommand(command) => {
                if tracked.is_typed()
                    && tracked.session.is_running()
                    && tracked.session.state() == SessionState::Connecting
                    && command.command.trim() == tracked.connection.line.trim()
                {
                    // The typed command whose start made this session.
                } else if command.command.trim() == tracked.connection.line.trim() {
                    let effects = tracked.session.command_started();
                    tracked.attempt += 1;
                    tracked.confirming_end = false;
                    tracked.exit_status = None;
                    tracked.retry_at = None;
                    let attempt = tracked.attempt;
                    let backspace = backspace_replacement(tracked.connection.backspace);
                    terminal.update(ctx, |view, _| view.set_ssh_backspace(backspace));
                    self.poll_open(id, attempt, ctx);
                    ctx.emit(SshSessionsEvent::Changed(id));
                    self.apply(id, effects, ctx);
                } else {
                    // A command line submitted in a session that has ZapNG's input.
                    tracked.session.input(&format!("{}\r", command.command));
                }
            }
            TerminalEvent::WriteBytesToPty { bytes } => {
                tracked.session.input(&String::from_utf8_lossy(bytes));
            }
            TerminalEvent::CtrlD => tracked.session.input("\x04"),
            TerminalEvent::ZmxSessionAttached(_) => {
                // One of a further host, or of another user, is not the connection's.
                let attached = terminal.read(ctx, |view, ctx| view.zmx_session_on(None, ctx));
                if tracked.session.is_running() && attached.is_some() {
                    tracked.zmx_session = attached;
                }
                // The toolbar marks the session the tab is in.
                ctx.emit(SshSessionsEvent::Changed(id));
            }
            // Left to the toolbar through an event: it reads the sessions, which it cannot
            // while they are being updated here.
            TerminalEvent::ZmxSwitchAsked(choice) => {
                ctx.emit(SshSessionsEvent::ZmxSwitchAsked(id, choice.clone()));
            }
            TerminalEvent::ZmxDetachAsked => ctx.emit(SshSessionsEvent::ZmxDetachAsked(id)),
            TerminalEvent::ZmxSessionsAsked { connect } => {
                ctx.emit(SshSessionsEvent::ZmxSessionsAsked(id, *connect));
            }
            TerminalEvent::ZmxSessionLeft => {
                // zmx's client said itself that it left, so the connection was not lost
                // under it: the session is forgotten at once. The toolbar hears of it also
                // where nothing was recorded, for a switch it waits on. One that left a
                // session of a further host leaves the terminal in the one around it.
                tracked.zmx_session =
                    terminal.read(ctx, |view, ctx| view.zmx_session_on(None, ctx));
                ctx.emit(SshSessionsEvent::Changed(id));
            }
            TerminalEvent::BlockCompleted {
                block, is_local, ..
            } => {
                if (*is_local || local_shell_in_front) && tracked.session.is_running() {
                    tracked.exit_status = Some(block.exit_code.value());
                }
                if tracked.zmx_session.is_some()
                    && tracked.session.state() == SessionState::Open
                    && zmx::runs_attach(&plain_command(&block.stylized_command))
                {
                    // The zmx client ended: the user left the session, or the connection
                    // was lost under it. Only in the first case is it forgotten.
                    let attempt = tracked.attempt;
                    let _ = ctx.spawn(
                        async move { Timer::after(END_CONFIRM * 2).await },
                        move |me, _, ctx| me.forget_zmx_session_if_left(id, attempt, ctx),
                    );
                }
                if tracked.session.is_running()
                    && !tracked.confirming_end
                    && Self::is_at_local_prompt(terminal, ctx)
                {
                    tracked.confirming_end = true;
                    let attempt = tracked.attempt;
                    let _ = ctx.spawn(
                        async move { Timer::after(END_CONFIRM).await },
                        move |me, _, ctx| me.confirm_end(id, attempt, ctx),
                    );
                }
                if let Some(way) = &mut tracked.way_to_further_host {
                    way.command_ended(&plain_command(&block.stylized_command));
                }
                self.look_at_shell_in_front(id, ctx);
            }
            TerminalEvent::SessionBootstrapped | TerminalEvent::ShellInFrontChanged => {
                self.look_at_shell_in_front(id, ctx)
            }
            _ => {}
        }
    }

    /// Has the terminal `id` go to the zmx session `zmx_session` of a further host once its
    /// connection is open, along the `ssh` lines `lines`.
    pub fn go_to_further_host(&mut self, id: EntityId, lines: Vec<String>, zmx_session: String) {
        if let Some(tracked) = self.sessions.get_mut(&id) {
            tracked.way_to_further_host = Some(WayToFurtherHost::new(lines, zmx_session));
        }
    }

    /// Another shell may have come to the front of the terminal `id`: tells the toolbar, and
    /// looks, as the shell gets to its prompt, whether it is the next one on the way to a
    /// further host.
    fn look_at_shell_in_front(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        ctx.emit(SshSessionsEvent::ShellMayHaveChanged(id));
        let Some(tracked) = self.sessions.get(&id) else {
            return;
        };
        if tracked.way_to_further_host.is_none() {
            return;
        }
        let attempt = tracked.attempt;
        for delay in FURTHER_HOST_LOOKS {
            let _ = ctx.spawn(
                async move { Timer::after(delay).await },
                move |me, _, ctx| me.go_on_to_further_host(id, attempt, ctx),
            );
        }
    }

    /// Runs the next line on the way to a further host where the shell it is for waits at its
    /// prompt.
    fn go_on_to_further_host(&mut self, id: EntityId, attempt: u64, ctx: &mut ModelContext<Self>) {
        let Some(shell) = self
            .terminal_view(id, ctx)
            .and_then(|terminal| terminal.read(ctx, |view, ctx| view.ssh_shell_at_prompt(ctx)))
        else {
            return;
        };
        let further_login = shell.reached_by.as_ref().map(|_| shell.login);
        if !self.is_at_idle_remote_prompt(id, further_login, ctx) {
            return;
        }
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        if tracked.attempt != attempt
            || tracked.session.state() != SessionState::Open
            // The profile's own line, its directory among it, comes first.
            || tracked.session.untyped_after_login().is_some()
        {
            return;
        }
        let Some(way) = &mut tracked.way_to_further_host else {
            return;
        };
        let line = match way.next_step(&shell) {
            Step::Wait => return,
            Step::GiveUp => {
                tracked.way_to_further_host = None;
                return;
            }
            Step::Run(line) => line,
            Step::Attach(line) => {
                tracked.way_to_further_host = None;
                line
            }
        };
        self.run_in_remote_shell(id, further_login, &line, ctx);
    }

    /// Looks again at a terminal that seemed to be back at its local prompt, and takes the
    /// session for over when it still is.
    fn confirm_end(&mut self, id: EntityId, attempt: u64, ctx: &mut ModelContext<Self>) {
        let Some(terminal) = self.terminal_view(id, ctx) else {
            return;
        };
        let at_local_prompt = Self::is_at_local_prompt(&terminal, ctx);
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        if tracked.attempt != attempt {
            return;
        }
        tracked.confirming_end = false;
        if !at_local_prompt || !tracked.session.is_running() {
            return;
        }
        let effects = tracked.session.ssh_exited(tracked.exit_status);
        let control_path = tracked.connection.control_path.clone();
        let disconnected_by_hand = tracked.session.disconnected_by_hand();
        terminal.update(ctx, |view, ctx| {
            view.set_ssh_backspace(None);
            if disconnected_by_hand {
                // ssh ends with an error then, which is no failure to mark the tab with.
                view.clear_failed_state(ctx);
            }
        });
        if tracked.is_typed() {
            // A typed ssh whose connection was lost runs again, as a profile's connects
            // again; one that ended otherwise leaves the tab to its local shell, as any
            // command does.
            let connects_again = effects.iter().any(|effect| {
                matches!(
                    effect,
                    SessionEffect::Reconnect | SessionEffect::ReconnectAfter { .. }
                )
            });
            if connects_again {
                self.leave_users_connection(id, ctx);
                ctx.emit(SshSessionsEvent::Changed(id));
                self.apply(id, effects, ctx);
            } else if let Some(tracked) = self.sessions.remove(&id) {
                self.end_tracked(tracked, ctx);
                ctx.emit(SshSessionsEvent::Changed(id));
            }
            return;
        }
        if let Some(toolbar) = &mut tracked.toolbar {
            toolbar.end(ctx);
        }
        self.leave_users_connection(id, ctx);
        self.drop_unused_forwards(&control_path);
        ctx.emit(SshSessionsEvent::Changed(id));
        self.apply(id, effects, ctx);
    }

    /// Forgets the zmx session of the terminal `id` when its client ended while the
    /// connection of attempt `attempt` stays open. A client that ended for a switch has
    /// attached to the next session by now, which is the one kept.
    fn forget_zmx_session_if_left(
        &mut self,
        id: EntityId,
        attempt: u64,
        ctx: &mut ModelContext<Self>,
    ) {
        let attached = self
            .terminal_view(id, ctx)
            .and_then(|terminal| terminal.read(ctx, |view, ctx| view.zmx_session_on(None, ctx)));
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        if tracked.attempt == attempt
            && tracked.session.is_running()
            && tracked.session.state() == SessionState::Open
            && tracked.zmx_session != attached
        {
            tracked.zmx_session = attached;
            ctx.emit(SshSessionsEvent::Changed(id));
        }
    }

    /// Waits for the connection of the attempt `attempt` to be there.
    fn poll_open(&mut self, id: EntityId, attempt: u64, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get(&id) else {
            return;
        };
        let control_path = tracked.connection.control_path.clone();
        // The toolbar's own connection lives apart from the tab's ssh, and says nothing of
        // whether that has logged in.
        let socket_is_its_own = tracked.socket_owner != SocketOwner::Toolbar;
        let _ = ctx.spawn(
            async move {
                Timer::after(OPEN_POLL).await;
                socket_is_its_own && connection_is_live(&control_path)
            },
            move |me, is_live, ctx| {
                let Some(tracked) = me.sessions.get(&id) else {
                    return;
                };
                if tracked.attempt != attempt
                    || !tracked.session.is_running()
                    || tracked.session.state() != SessionState::Connecting
                {
                    return;
                }
                // A session that got ZapNG's input on the remote side is open whatever
                // became of the socket.
                let is_remote = me.terminal_view(id, ctx).is_some_and(|terminal| {
                    terminal.read(ctx, |view, ctx| {
                        view.active_session_is_local(ctx) == Some(false)
                    })
                });
                if is_live || is_remote || me.terminal_tells_login(id, ctx) {
                    me.on_opened(id, ctx);
                } else {
                    me.poll_open(id, attempt, ctx);
                }
            },
        );
    }

    /// Whether the ssh of the terminal `id` has logged in, as its terminal's mode tells: an
    /// ssh that opened a remote terminal takes every key itself (the terminal is no longer
    /// read a line at a time, which it is while ssh asks a password); a typed one that
    /// opened none has run a while with what is typed shown and no question pending.
    ///
    /// For a launched profile this is what tells it when no connection listens at the
    /// session's control socket: the command to a host of the user's ssh configuration, or
    /// to where a typed ssh leads, names no socket and leaves sharing to that configuration.
    fn terminal_tells_login(&self, id: EntityId, ctx: &AppContext) -> bool {
        let Some(tracked) = self.sessions.get(&id) else {
            return false;
        };
        let Some(fd) = self
            .terminal_view(id, ctx)
            .and_then(|terminal| terminal.read(ctx, |view, _| view.pty_fd()))
        else {
            return false;
        };
        let Some(mode) = super::foreground::terminal_mode(fd) else {
            return false;
        };
        if !mode.job_in_foreground {
            return false;
        }
        match &tracked.typed {
            Some(typed)
                if matches!(
                    typed.ssh.kind,
                    TypedKind::ForwardsOnly | TypedKind::NoTerminal
                ) =>
            {
                mode.echo
                    && mode.canonical
                    && is_quiet_login(
                        &String::from_utf8_lossy(&typed.output),
                        typed.started.elapsed(),
                        typed.last_output.elapsed(),
                    )
            }
            // A launched profile opens the remote login shell, in a terminal.
            Some(_) | None => !mode.canonical,
        }
    }

    /// Whether the saved password of the terminal `id`'s typed ssh answers, or just answered,
    /// its password question, so that ZapNG's own password menu stays away.
    pub fn fills_typed_password(&self, id: EntityId) -> bool {
        let Some(typed) = self
            .sessions
            .get(&id)
            .and_then(|tracked| tracked.typed.as_ref())
        else {
            return false;
        };
        match &typed.password {
            TypedPasswordFill::None => false,
            TypedPasswordFill::Loading | TypedPasswordFill::Ready(..) => true,
            TypedPasswordFill::Sent(at) => at.elapsed() < TYPED_PASSWORD_QUIET,
        }
    }

    /// Reads the saved password of the one profile the typed ssh of the terminal `id` logs
    /// in to, off the main thread, for its first password question.
    fn load_typed_password(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(typed) = self
            .sessions
            .get_mut(&id)
            .and_then(|tracked| tracked.typed.as_mut())
        else {
            return;
        };
        let document = SshProfiles::as_ref(ctx).document();
        let Some(found) =
            typed_password_slot(document, &typed.ssh, |name| std::env::var(name).ok())
        else {
            return;
        };
        typed.password = TypedPasswordFill::Loading;
        let (slot, kind) = found.slot;
        let _ = ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || KeychainSecretStore.get(&slot, kind))
                    .await
                    .ok()
                    .and_then(|read| {
                        read.inspect_err(|error| {
                            log::warn!("ssh: reading the saved password of a typed ssh: {error}")
                        })
                        .ok()
                    })
                    .flatten()
            },
            move |me, password, ctx| {
                let Some(tracked) = me.sessions.get_mut(&id) else {
                    return;
                };
                let connecting = tracked.session.state() == SessionState::Connecting;
                let Some(typed) = tracked.typed.as_mut() else {
                    return;
                };
                if !matches!(typed.password, TypedPasswordFill::Loading) {
                    return;
                }
                typed.password = match password {
                    Some(password) if connecting => TypedPasswordFill::Ready(password, found.host),
                    _ => TypedPasswordFill::None,
                };
                // The question may already be on the screen.
                me.fill_typed_password(id, ctx);
            },
        );
    }

    /// Types the saved password into the typed ssh of the terminal `id` when what it
    /// printed last is its question for that password; once.
    fn fill_typed_password(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let connecting = tracked.session.state() == SessionState::Connecting;
        let Some(typed) = tracked.typed.as_mut() else {
            return;
        };
        let TypedPasswordFill::Ready(password, host) = &typed.password else {
            return;
        };
        if !connecting {
            typed.password = TypedPasswordFill::None;
            return;
        }
        let Some(user) = typed.ssh.user.as_deref() else {
            return;
        };
        let output = String::from_utf8_lossy(&typed.output);
        if !typed_password_question(&output, user, &[&typed.ssh.host, host]) {
            return;
        }
        let mut bytes = Zeroizing::new(password.as_bytes().to_vec());
        bytes.push(b'\n');
        typed.password = TypedPasswordFill::Sent(Instant::now());
        if let Some(terminal) = self.terminal_view(id, ctx) {
            terminal.update(ctx, |view, ctx| view.write_to_pty(bytes.to_vec(), ctx));
        }
    }

    fn on_opened(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let effects = tracked.session.opened(Instant::now(), looks_like_prompt);
        // ssh was started with the profile's forwards, over a shared connection too.
        let forwards = self
            .forwards
            .entry(tracked.connection.control_path.clone())
            .or_default();
        for forward in &tracked.connection.forwards {
            forwards.add(forward.clone());
        }
        ctx.emit(SshSessionsEvent::Changed(id));
        self.look_for_shared_connection(id, ctx);
        self.apply(id, effects, ctx);
    }

    fn on_output(&mut self, id: EntityId, bytes: &[u8], ctx: &mut ModelContext<Self>) {
        // Once ssh has ended, the prompt is the local shell's own.
        let ssh_in_front = self
            .terminal_view(id, ctx)
            .and_then(|terminal| terminal.read(ctx, |view, _| view.pty_fd()))
            .and_then(super::foreground::terminal_mode)
            .is_none_or(|mode| mode.job_in_foreground);
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        // A typed ssh has no socket to tell that it logged in: the remote shell's first
        // prompt does.
        if let Some(typed) = tracked.typed.as_mut()
            && tracked.session.is_running()
            && tracked.session.state() == SessionState::Connecting
        {
            typed.push_output(bytes);
            if ssh_in_front && looks_like_prompt(&typed.output) {
                typed.output.clear();
                typed.password = TypedPasswordFill::None;
                self.on_opened(id, ctx);
                return;
            }
            self.fill_typed_password(id, ctx);
        }
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let effects = tracked
            .session
            .output(bytes, Instant::now(), looks_like_prompt);
        self.apply(id, effects, ctx);
    }

    /// The control socket of an open connection of the profile `profile_id`, from any of
    /// its tabs: commands for its host go over it without asking anything again. `None` where
    /// no connection listens, as with an ssh whose command names no socket.
    pub fn open_socket_of_profile(&self, profile_id: &str, ctx: &AppContext) -> Option<String> {
        if profile_id.is_empty() {
            return None;
        }
        self.sessions
            .iter()
            .filter(|(_, tracked)| tracked.session.state() == SessionState::Open)
            .filter(|(id, _)| {
                self.launch(**id, ctx)
                    .is_some_and(|launch| launch.profile_id == profile_id)
            })
            .map(|(_, tracked)| &tracked.connection.control_path)
            .find(|control_path| socket_file(control_path).exists())
            .cloned()
    }

    /// Runs `line` in the remote shell of the terminal `id` through ZapNG's input, when that
    /// shell waits at its prompt with nothing typed, on the host `further_login` tells as
    /// [`Self::is_at_idle_remote_prompt`] has it, and says whether it did. Anywhere else
    /// nothing is run and nothing is typed: a line written to the terminal would be read by
    /// whatever program has it.
    pub fn run_in_remote_shell(
        &mut self,
        id: EntityId,
        further_login: Option<SessionId>,
        line: &str,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        if !self.is_at_idle_remote_prompt(id, further_login, ctx) {
            return false;
        }
        let Some(terminal) = self.terminal_view(id, ctx) else {
            return false;
        };
        terminal.update(ctx, |view, ctx| {
            view.execute_command_or_set_pending(line, ctx);
        });
        true
    }

    /// The user's command to reconnect the session in the terminal `id`.
    pub fn reconnect(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let effects = tracked.session.request_reconnect();
        ctx.emit(SshSessionsEvent::Changed(id));
        self.apply(id, effects, ctx);
    }

    /// The user's command to disconnect the session in the terminal `id`, or to stop
    /// connecting it again after a lost connection: its tab stays at its local shell.
    pub fn disconnect(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        tracked.retry_at = None;
        let effects = tracked.session.disconnect();
        if tracked.is_typed() && tracked.session.state() == SessionState::Closed {
            // The typed ssh is over: the tab is its local shell's again.
            if let Some(tracked) = self.sessions.remove(&id) {
                self.end_tracked(tracked, ctx);
            }
            ctx.emit(SshSessionsEvent::Changed(id));
            return;
        }
        ctx.emit(SshSessionsEvent::Changed(id));
        self.apply(id, effects, ctx);
    }

    /// Ctrl-c in the terminal `id`: while its session waits to connect again, the attempts
    /// stop. Says whether they did, so that the key does nothing else.
    pub fn stop_waiting_to_reconnect(
        &mut self,
        id: EntityId,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        if !self
            .sessions
            .get(&id)
            .is_some_and(TrackedSession::waits_for_retry)
        {
            return false;
        }
        self.disconnect(id, ctx);
        true
    }

    /// Whether Esc in the terminal `id` is its session's: while it offers to connect again or
    /// waits to, Esc connects at once, as any other key does.
    pub fn takes_escape(&self, id: EntityId) -> bool {
        self.sessions
            .get(&id)
            .is_some_and(|tracked| tracked.offers_reconnect() || tracked.waits_for_retry())
    }

    /// Waits `delay` for the attempt `attempt` to connect again, showing the wait.
    fn retry_later(
        &mut self,
        id: EntityId,
        terminal: &ViewHandle<TerminalView>,
        attempt: u32,
        delay: Duration,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        tracked.retry_at = Some(Instant::now() + delay);
        // ssh's failure is not the tab's: it is being taken care of.
        terminal.update(ctx, |view, ctx| view.clear_failed_state(ctx));
        ctx.emit(SshSessionsEvent::Changed(id));
        let _ = ctx.spawn(
            async move { Timer::after(delay).await },
            move |me, _, ctx| me.retry_due(id, attempt, ctx),
        );
        self.tick_retry(id, attempt, ctx);
    }

    /// Shows the wait for the attempt `attempt` anew every second while it lasts.
    fn tick_retry(&mut self, id: EntityId, attempt: u32, ctx: &mut ModelContext<Self>) {
        let _ = ctx.spawn(
            async move { Timer::after(RETRY_TICK).await },
            move |me, _, ctx| {
                let waiting = me.sessions.get(&id).is_some_and(|tracked| {
                    tracked.retry_at.is_some() && tracked.session.retry() == Some(attempt)
                });
                if waiting {
                    ctx.emit(SshSessionsEvent::Changed(id));
                    me.tick_retry(id, attempt, ctx);
                }
            },
        );
    }

    fn retry_due(&mut self, id: EntityId, attempt: u32, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let effects = tracked.session.reconnect_due(attempt);
        if !effects.is_empty() {
            tracked.retry_at = None;
        }
        self.apply(id, effects, ctx);
    }

    /// A key was pressed in the terminal `id` while its session offers to reconnect, or
    /// waits to.
    pub fn key_pressed(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let effects = tracked.session.key_pressed();
        if !effects.is_empty() {
            ctx.emit(SshSessionsEvent::Changed(id));
        }
        self.apply(id, effects, ctx);
    }

    /// The user answered the question `question` about a changed host key: the sessions
    /// that asked it connect again when `reconnects`.
    fn on_host_key_answered(
        &mut self,
        question: u64,
        reconnects: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let waiting: Vec<EntityId> = self
            .sessions
            .iter()
            .filter(|(_, tracked)| tracked.asked_host_key == Some(question))
            .map(|(id, _)| *id)
            .collect();
        for id in waiting {
            if let Some(tracked) = self.sessions.get_mut(&id) {
                tracked.asked_host_key = None;
                // A session the user has meanwhile started again is left alone.
                if reconnects && !tracked.session.is_running() {
                    let effects = tracked.session.request_reconnect();
                    self.apply(id, effects, ctx);
                }
            }
        }
    }

    fn apply(&mut self, id: EntityId, effects: Vec<SessionEffect>, ctx: &mut ModelContext<Self>) {
        for effect in effects {
            let Some(terminal) = self.terminal_view(id, ctx) else {
                return;
            };
            match effect {
                SessionEffect::Type(text) => terminal.update(ctx, |view, ctx| {
                    view.write_to_pty(text.into_bytes(), ctx);
                }),
                SessionEffect::EndSsh => self.end_ssh(id, &terminal, Instant::now(), ctx),
                SessionEffect::ClearTerminal => terminal.update(ctx, |view, ctx| {
                    view.handle_action(&TerminalAction::ClearBuffer, ctx);
                }),
                SessionEffect::CloseTab => terminal.update(ctx, |view, ctx| {
                    view.handle_action(&TerminalAction::Close, ctx);
                }),
                SessionEffect::Reconnect => self.connect_again(id, &terminal, ctx),
                SessionEffect::ReconnectAfter { attempt, delay } => {
                    self.retry_later(id, &terminal, attempt, delay, ctx)
                }
                SessionEffect::AskChangedHostKey(changed) => {
                    let Some(tracked) = self.sessions.get_mut(&id) else {
                        return;
                    };
                    let profile_name = tracked.connection.name.clone();
                    let question = SshAskpass::handle(ctx).update(ctx, |askpass, ctx| {
                        askpass.ask_changed_host_key(changed, profile_name, ctx)
                    });
                    if let Some(tracked) = self.sessions.get_mut(&id) {
                        tracked.asked_host_key = Some(question);
                    }
                }
            }
        }
    }

    /// Ends the ssh that runs in `terminal` from this side, writing nothing into the
    /// terminal: the ssh in the terminal's foreground job gets a signal, as a profile's ssh
    /// and a typed one both are such a process. Before the login, the local shell may not
    /// have started ssh yet, and it is looked for again until [`END_SSH_WITHIN`] after
    /// `asked`. Where none is found, the session's connection is told to exit at its control
    /// socket, unless that is the toolbar's own second connection, which says nothing to the
    /// tab's ssh, or the user's, which others may use; then the user is told.
    fn end_ssh(
        &mut self,
        id: EntityId,
        terminal: &ViewHandle<TerminalView>,
        asked: Instant,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(attempt) = self.sessions.get(&id).map(|tracked| tracked.attempt) else {
            return;
        };
        let fd = terminal.read(ctx, |view, _| view.pty_fd());
        let _ = ctx.spawn(
            async move {
                match fd {
                    Some(fd) => tokio::task::spawn_blocking(move || {
                        super::foreground::end_foreground_ssh(fd)
                    })
                    .await
                    .unwrap_or(false),
                    None => false,
                }
            },
            move |me, ended, ctx| {
                if ended {
                    return;
                }
                let Some(tracked) = me.sessions.get(&id) else {
                    return;
                };
                if !tracked.session.is_running() || tracked.attempt != attempt {
                    return;
                }
                if tracked.session.ends_before_login() && asked.elapsed() < END_SSH_WITHIN {
                    let _ = ctx.spawn(
                        async move { Timer::after(END_SSH_LOOK).await },
                        move |me, _, ctx| me.look_again_to_end_ssh(id, attempt, asked, ctx),
                    );
                    return;
                }
                if tracked.socket_owner == SocketOwner::Tab {
                    exit_master(tracked.connection.control_path.clone());
                } else if let Some(terminal) = me.terminal_view(id, ctx) {
                    let message = crate::t!("ssh-profiles-session-end-failed");
                    me.toast(&terminal, DismissibleToast::error(message), ctx);
                }
            },
        );
    }

    /// Looks again for the ssh of the attempt `attempt` that [`Self::end_ssh`] did not find,
    /// unless it has ended by itself meanwhile.
    fn look_again_to_end_ssh(
        &mut self,
        id: EntityId,
        attempt: u64,
        asked: Instant,
        ctx: &mut ModelContext<Self>,
    ) {
        let still_runs = self
            .sessions
            .get(&id)
            .is_some_and(|tracked| tracked.session.is_running() && tracked.attempt == attempt);
        if still_runs && let Some(terminal) = self.terminal_view(id, ctx) {
            self.end_ssh(id, &terminal, asked, ctx);
        }
    }

    /// Starts ssh again in `terminal`, for its profile with the defaults as they are now.
    fn connect_again(
        &mut self,
        id: EntityId,
        terminal: &ViewHandle<TerminalView>,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(tracked) = self.sessions.get_mut(&id) {
            tracked.way_to_further_host = None;
        }
        if let Some(tracked) = self.sessions.get_mut(&id)
            && let Some(typed) = tracked.typed.as_mut()
        {
            // The typed command runs again as it was typed; one that opened a remote shell
            // gets back into the zmx session the lost connection was in.
            typed.output.clear();
            typed.password = TypedPasswordFill::None;
            let mut setup = tracked.connection.setup.clone();
            setup.after_login = tracked
                .zmx_session
                .as_deref()
                .filter(|_| typed.ssh.kind == TypedKind::Shell)
                .map(zmx_reattach_line);
            tracked.session.restart_with(setup);
            let line = tracked.connection.line.clone();
            ctx.emit(SshSessionsEvent::Changed(id));
            self.load_typed_password(id, ctx);
            terminal.update(ctx, |view, ctx| {
                view.execute_command_or_set_pending(&line, ctx)
            });
            return;
        }
        let Some(mut launched) = self.launch(id, ctx) else {
            return;
        };
        let Some(profile) = launched.profile(SshProfiles::as_ref(ctx)) else {
            let message = crate::t!("ssh-profiles-terminal-profile-missing");
            self.toast(terminal, DismissibleToast::error(message), ctx);
            self.stop_retrying(id, ctx);
            return;
        };
        let prepared = prepare_connection(&profile, launched.asked_user.as_deref(), ctx);
        let (mut connection, launch) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                self.toast(terminal, DismissibleToast::error(error.to_string()), ctx);
                self.stop_retrying(id, ctx);
                return;
            }
        };
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        // The questions of the new attempt start over: a saved password is tried again.
        if let Some(token) = &tracked.askpass_token {
            SshAskpass::handle(ctx).update(ctx, |askpass, _| askpass.restart_launch(token, launch));
        }
        if !tracked.types_after_login {
            connection.setup.after_login = None;
        }
        if let Some(zmx_session) = &tracked.zmx_session {
            // Back to the zmx session the lost connection was in, in place of the
            // profile's.
            let resolved = SshProfiles::as_ref(ctx).document().resolve(&profile);
            connection.setup.after_login = Some(reattach_after_login_line(
                &resolved.settings,
                zmx_session,
                tracked.types_after_login,
            ));
        }
        tracked.session.restart_with(connection.setup.clone());
        tracked.asked_host_key = None;
        let line = connection.line.clone();
        tracked.toolbar = ToolbarConnection::beside(&connection);
        tracked.socket_owner = owner_beside(&tracked.toolbar);
        tracked.connection = connection;
        ctx.emit(SshSessionsEvent::Changed(id));
        self.look_up_destination(id, ctx);
        // The terminal tells its session by the line that started it.
        launched.command = line.clone();
        terminal.update(ctx, |view, ctx| {
            view.set_ssh_profile_launch(launched);
            view.execute_command_or_set_pending(&line, ctx);
        });
    }

    /// Gives up connecting again when the profile can no longer be connected to.
    fn stop_retrying(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        if let Some(tracked) = self.sessions.get_mut(&id) {
            tracked.retry_at = None;
            let _ = tracked.session.disconnect();
            ctx.emit(SshSessionsEvent::Changed(id));
        }
    }

    fn toast(
        &self,
        terminal: &ViewHandle<TerminalView>,
        toast: DismissibleToast<crate::workspace::WorkspaceAction>,
        ctx: &mut ModelContext<Self>,
    ) {
        let window_id = terminal.window_id(ctx);
        ToastStack::handle(ctx).update(ctx, |toast_stack, ctx| {
            toast_stack.add_ephemeral_toast(toast, window_id, ctx);
        });
    }

    /// Tells the user that the profile of the terminal `id` is gone, so that nothing more
    /// can be opened for its host.
    pub fn tell_profile_is_missing(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        if let Some(terminal) = self.terminal_view(id, ctx) {
            let message = crate::t!("ssh-profiles-terminal-profile-missing");
            self.toast(&terminal, DismissibleToast::error(message), ctx);
        }
    }

    /// Forwards `forward` over the live connection of the terminal `id`.
    pub fn add_forward(
        &mut self,
        id: EntityId,
        forward: ForwardedPort,
        ctx: &mut ModelContext<Self>,
    ) {
        self.change_forward(id, forward, ControlOperation::Forward, ctx);
    }

    /// Stops forwarding `forward` over the live connection of the terminal `id`.
    pub fn remove_forward(
        &mut self,
        id: EntityId,
        forward: ForwardedPort,
        ctx: &mut ModelContext<Self>,
    ) {
        self.change_forward(id, forward, ControlOperation::Cancel, ctx);
    }

    fn change_forward(
        &mut self,
        id: EntityId,
        forward: ForwardedPort,
        operation: ControlOperation,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(tracked) = self.sessions.get(&id) else {
            return;
        };
        if tracked.session.state() != SessionState::Open {
            return;
        }
        self.leave_gone_connection(id, ctx);
        let Some(tracked) = self.sessions.get(&id) else {
            return;
        };
        let control_path = tracked.connection.control_path.clone();
        let owner = tracked.socket_owner;
        let master =
            (owner == SocketOwner::Toolbar).then(|| self.master_setup(id, ctx).unwrap_or_default());
        let args = control_args(&control_path, operation, Some(&forward));
        let socket = control_path.clone();
        let _ = ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || {
                    // The toolbar's own connection is made first.
                    if let Some((master_args, env)) = master
                        && ensure_master(&socket, &master_args, &env).is_err()
                    {
                        return false;
                    }
                    run_ssh(&args)
                })
                .await
                .unwrap_or(false)
            },
            move |me, succeeded, ctx| {
                if succeeded && owner == SocketOwner::User {
                    let added = me.added_to_users.entry(control_path.clone()).or_default();
                    if operation == ControlOperation::Cancel {
                        added.remove(&forward);
                    } else {
                        added.add(forward.clone());
                    }
                }
                me.on_forward_changed(id, control_path.clone(), forward, operation, succeeded, ctx);
                // The session may have ended meanwhile.
                me.drop_unused_forwards(&control_path);
            },
        );
    }

    fn on_forward_changed(
        &mut self,
        id: EntityId,
        control_path: String,
        forward: ForwardedPort,
        operation: ControlOperation,
        succeeded: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        if succeeded {
            let forwards = self.forwards.entry(control_path.clone()).or_default();
            match operation {
                ControlOperation::Cancel => {
                    forwards.remove(&forward);
                }
                _ => {
                    forwards.add(forward.clone());
                }
            }
        }
        let message = forward_message(&forward, operation, succeeded);
        // Every tab on that connection lists its forwards.
        let tabs: Vec<EntityId> = self
            .sessions
            .iter()
            .filter(|(_, tracked)| tracked.connection.control_path == control_path)
            .map(|(id, _)| *id)
            .collect();
        for tab in tabs {
            ctx.emit(SshSessionsEvent::Changed(tab));
        }
        if let Some(terminal) = self.terminal_view(id, ctx) {
            let toast = if succeeded {
                DismissibleToast::success(message)
            } else {
                DismissibleToast::error(message)
            };
            self.toast(&terminal, toast, ctx);
        }
    }
}

/// What is said about a forward that was added or removed, or could not be.
fn forward_message(
    forward: &ForwardedPort,
    operation: ControlOperation,
    succeeded: bool,
) -> String {
    let forward = forward.to_string();
    match (operation, succeeded) {
        (ControlOperation::Cancel, true) => {
            crate::t!("ssh-profiles-session-forward-stopped", forward = forward)
        }
        (ControlOperation::Cancel, false) => {
            crate::t!(
                "ssh-profiles-session-forward-stop-failed",
                forward = forward
            )
        }
        (_, true) => crate::t!("ssh-profiles-session-forwarded", forward = forward),
        (_, false) => crate::t!("ssh-profiles-session-forward-failed", forward = forward),
    }
}

/// What the command `terminal` runs has printed so far, its last lines. A line that is still
/// being written has no line break behind it.
fn printed_so_far(terminal: &TerminalView) -> String {
    /// More than [`TYPED_OUTPUT_KEPT`] takes in a terminal of any usual width.
    const ROWS: usize = 32;
    let model = terminal.model.lock();
    let grid = model.block_list().active_block().output_grid();
    let mut text = grid.contents_to_string_with_secrets_unobfuscated(false, Some(ROWS));
    if !text.is_empty() && !text.ends_with('\n') && grid.grid_handler().cursor_point().col == 0 {
        text.push('\n');
    }
    text
}

/// Whether an ssh that opens no remote terminal is taken for logged in: `output` is what it
/// printed last, `silent` for how long it has printed nothing more, and `running` for how
/// long it has run. No question may be left open, and one that was answered has to have been
/// accepted, which only ssh's silence tells.
fn is_quiet_login(output: &str, running: Duration, silent: Duration) -> bool {
    match login_output(output) {
        LoginOutput::Asking => false,
        LoginOutput::Answered => silent >= ANSWERED_LOGIN,
        LoginOutput::Quiet => running >= QUIET_LOGIN,
    }
}

/// A block's command as it was typed, without the escapes that colour it.
fn plain_command(stylized: &[u8]) -> String {
    static ESCAPES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new("\x1b\\[[0-?]*[ -/]*[@-~]").expect("a valid pattern")
    });
    ESCAPES
        .replace_all(&String::from_utf8_lossy(stylized), "")
        .into_owned()
}

/// Whether output ends in what looks like a shell's prompt.
fn looks_like_prompt(output: &[u8]) -> bool {
    super::shell_prompt::bytes_look_like_shell_prompt(output)
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
