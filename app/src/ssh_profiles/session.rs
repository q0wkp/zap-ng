// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The sessions of SSH profiles in terminal tabs: which profile each tab was opened for,
//! and what follows from it while its ssh runs and when it ends. The model listens to the
//! tab's terminal (its output, what is sent into it, the command that ends) and lets
//! [`Session`] decide; it types the login scripts, clears the connection log, reconnects,
//! closes the tab, and forwards ports over the connection's control socket.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use async_stream::stream;
use warpui::r#async::Timer;
use warpui::{
    AppContext, Entity, EntityId, ModelContext, SingletonEntity, TypedActionView, ViewHandle,
    WeakViewHandle,
};
use zap_ng_ssh_manager::profiles::{
    BackspaceMode, ChangedHostKeyChoice, CommandError, ControlOperation, ForwardedPort, Forwards,
    Launch, Profile, Session, SessionEffect, SessionEnd, SessionSetup, SessionState, control_args,
    ssh_command,
};

use super::connection::{login_as, session_command_options};
use super::{SshAskpass, SshAskpassEvent, SshProfileLaunch, SshProfiles};
use crate::terminal::view::TerminalAction;
use crate::terminal::{Event as TerminalEvent, TerminalView};
use crate::view_components::DismissibleToast;
use crate::workspace::ToastStack;

/// How often a connecting session is looked at to see whether its connection is there.
const OPEN_POLL: Duration = Duration::from_millis(300);
/// How long after a command ended in the tab the tab is looked at again before the session
/// is taken for over, so that a block ending while a remote shell starts is not mistaken
/// for ssh's end.
const END_CONFIRM: Duration = Duration::from_millis(150);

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
    /// The socket at which the connection takes commands while it runs.
    pub control_path: String,
    /// Whether further tabs of the profile go over the same connection.
    pub shares_connection: bool,
    /// The tab's title, when the profile fixes it.
    pub title: Option<String>,
    pub setup: SessionSetup,
    pub backspace: BackspaceMode,
    /// The ports the profile forwards from the start.
    pub forwards: Vec<ForwardedPort>,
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
    let shares_connection = resolved.settings.reuse_session;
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
fn socket_file(control_path: &str) -> PathBuf {
    match (control_path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(control_path),
    }
}

/// Runs ssh with `args` and says whether it succeeded. It never reads the terminal.
fn run_ssh(args: &[String]) -> bool {
    std::process::Command::new("ssh")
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

/// The session of an SSH profile in one terminal.
pub struct TrackedSession {
    /// Whether the session types what the profile types after login. A pane split from a
    /// session does not: it opens a shell next to the one it was split from.
    types_after_login: bool,
    connection: SshConnection,
    /// The token under which the tab's ssh puts its questions.
    askpass_token: Option<String>,
    session: Session,
    terminal: WeakViewHandle<TerminalView>,
    /// Counts the connection attempts, so that what was scheduled for an earlier one stops.
    attempt: u64,
    /// The question about a changed host key the user is being asked for this session.
    asked_host_key: Option<u64>,
    confirming_end: bool,
}

impl TrackedSession {
    pub fn connection(&self) -> &SshConnection {
        &self.connection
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

    pub fn end(&self) -> Option<&SessionEnd> {
        self.session.end()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshSessionsEvent {
    /// The session in this terminal changed: its state, or the ports its connection
    /// forwards.
    Changed(EntityId),
}

#[derive(Default)]
pub struct SshSessions {
    sessions: HashMap<EntityId, TrackedSession>,
    /// The ports each live connection forwards, by its control socket.
    forwards: HashMap<String, Forwards>,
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
        let id = terminal.id();
        if !types_after_login {
            connection.setup.after_login = None;
        }
        let tracked = TrackedSession {
            types_after_login,
            session: Session::new(connection.setup.clone()),
            connection,
            askpass_token,
            terminal: terminal.downgrade(),
            attempt: 0,
            asked_host_key: None,
            confirming_end: false,
        };
        let is_new = self.sessions.insert(id, tracked).is_none();
        if is_new {
            ctx.subscribe_to_view(terminal, move |me, terminal, event, ctx| {
                me.on_terminal_event(&terminal, event, ctx);
            });
            if let Some(reads) = terminal.read(ctx, |view, ctx| view.inactive_pty_reads_rx(ctx)) {
                let output = stream! {
                    let mut reads = reads.activate_cloned();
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
    #[cfg(feature = "integration_tests")]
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
        self.sessions.insert(
            id,
            TrackedSession {
                types_after_login: false,
                session,
                connection,
                askpass_token: None,
                terminal: terminal.downgrade(),
                attempt: 0,
                asked_host_key: None,
                confirming_end: false,
            },
        );
        ctx.emit(SshSessionsEvent::Changed(id));
    }

    /// Shows the session of the terminal `id` as ended by its host, without acting on it.
    #[cfg(feature = "integration_tests")]
    pub(crate) fn show_ended_for_test(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        if let Some(tracked) = self.sessions.get_mut(&id) {
            let _ = tracked.session.ssh_exited();
            ctx.emit(SshSessionsEvent::Changed(id));
        }
    }

    /// The terminal `id` is gone.
    fn forget(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.remove(&id) else {
            return;
        };
        if let Some(token) = &tracked.askpass_token {
            SshAskpass::handle(ctx).update(ctx, |askpass, _| askpass.end_launch(token));
        }
        self.drop_unused_forwards(&tracked.connection.control_path);
    }

    /// Forgets the forwards of the connection at `control_path` once no running session
    /// uses it.
    fn drop_unused_forwards(&mut self, control_path: &str) {
        let in_use = self.sessions.values().any(|tracked| {
            tracked.connection.control_path == control_path && tracked.session.is_running()
        });
        if !in_use {
            self.forwards.remove(control_path);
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

    /// Whether the remote shell of the session in `terminal` waits with nothing typed: it
    /// has ZapNG's input, which holds what the user types until it is submitted, and runs
    /// no command.
    fn is_at_empty_remote_prompt(&self, id: EntityId, ctx: &AppContext) -> bool {
        self.terminal_view(id, ctx).is_some_and(|terminal| {
            terminal.read(ctx, |view, ctx| {
                view.active_session_is_local(ctx) == Some(false) && !view.is_long_running()
            })
        })
    }

    /// Whether the terminal stands at its local shell's prompt with nothing running.
    fn is_at_local_prompt(terminal: &ViewHandle<TerminalView>, ctx: &AppContext) -> bool {
        terminal.read(ctx, |view, ctx| {
            view.active_session_is_local(ctx) == Some(true) && !view.is_long_running()
        })
    }

    fn on_terminal_event(
        &mut self,
        terminal: &ViewHandle<TerminalView>,
        event: &TerminalEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        let id = terminal.id();
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        match event {
            TerminalEvent::ExecuteCommand(command) => {
                if command.command.trim() == tracked.connection.line.trim() {
                    tracked.session.command_started();
                    tracked.attempt += 1;
                    tracked.confirming_end = false;
                    let attempt = tracked.attempt;
                    let backspace = backspace_replacement(tracked.connection.backspace);
                    terminal.update(ctx, |view, _| view.set_ssh_backspace(backspace));
                    self.poll_open(id, attempt, ctx);
                    ctx.emit(SshSessionsEvent::Changed(id));
                } else {
                    // A command line submitted in a session that has ZapNG's input.
                    tracked.session.input(&format!("{}\r", command.command));
                }
            }
            TerminalEvent::WriteBytesToPty { bytes } => {
                tracked.session.input(&String::from_utf8_lossy(bytes));
            }
            TerminalEvent::CtrlD => tracked.session.input("\x04"),
            TerminalEvent::BlockCompleted { .. } => {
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
            }
            _ => {}
        }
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
        let effects = tracked.session.ssh_exited();
        let control_path = tracked.connection.control_path.clone();
        terminal.update(ctx, |view, _| view.set_ssh_backspace(None));
        self.drop_unused_forwards(&control_path);
        ctx.emit(SshSessionsEvent::Changed(id));
        self.apply(id, effects, ctx);
    }

    /// Waits for the connection of the attempt `attempt` to be there.
    fn poll_open(&mut self, id: EntityId, attempt: u64, ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get(&id) else {
            return;
        };
        let control_path = tracked.connection.control_path.clone();
        let _ = ctx.spawn(
            async move {
                Timer::after(OPEN_POLL).await;
                connection_is_live(&control_path)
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
                if is_live || is_remote {
                    me.on_opened(id, ctx);
                } else {
                    me.poll_open(id, attempt, ctx);
                }
            },
        );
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
        self.apply(id, effects, ctx);
    }

    fn on_output(&mut self, id: EntityId, bytes: &[u8], ctx: &mut ModelContext<Self>) {
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let effects = tracked
            .session
            .output(bytes, Instant::now(), looks_like_prompt);
        self.apply(id, effects, ctx);
    }

    /// The user's command to reconnect the session in the terminal `id`.
    pub fn reconnect(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let at_empty_prompt = self.is_at_empty_remote_prompt(id, ctx);
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let effects = tracked.session.request_reconnect(at_empty_prompt);
        ctx.emit(SshSessionsEvent::Changed(id));
        self.apply(id, effects, ctx);
    }

    /// The user's command to disconnect the session in the terminal `id`: its tab stays.
    pub fn disconnect(&mut self, id: EntityId, ctx: &mut ModelContext<Self>) {
        let at_empty_prompt = self.is_at_empty_remote_prompt(id, ctx);
        let Some(tracked) = self.sessions.get_mut(&id) else {
            return;
        };
        let effects = tracked.session.disconnect(at_empty_prompt);
        self.apply(id, effects, ctx);
    }

    /// A key was pressed in the terminal `id` while its session offers to reconnect.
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
                    let effects = tracked.session.request_reconnect(false);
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
                SessionEffect::ClearTerminal => terminal.update(ctx, |view, ctx| {
                    view.handle_action(&TerminalAction::ClearBuffer, ctx);
                }),
                SessionEffect::CloseTab => terminal.update(ctx, |view, ctx| {
                    view.handle_action(&TerminalAction::Close, ctx);
                }),
                SessionEffect::Reconnect => self.connect_again(id, &terminal, ctx),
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

    /// Starts ssh again in `terminal`, for its profile with the defaults as they are now.
    fn connect_again(
        &mut self,
        id: EntityId,
        terminal: &ViewHandle<TerminalView>,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(mut launched) = self.launch(id, ctx) else {
            return;
        };
        let Some(profile) = launched.profile(SshProfiles::as_ref(ctx)) else {
            let message = crate::t!("ssh-profiles-terminal-profile-missing");
            self.toast(terminal, DismissibleToast::error(message), ctx);
            return;
        };
        let prepared = prepare_connection(&profile, launched.asked_user.as_deref(), ctx);
        let (mut connection, launch) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                self.toast(terminal, DismissibleToast::error(error.to_string()), ctx);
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
        tracked.session.restart_with(connection.setup.clone());
        tracked.asked_host_key = None;
        let line = connection.line.clone();
        tracked.connection = connection;
        ctx.emit(SshSessionsEvent::Changed(id));
        // The terminal tells its session by the line that started it.
        launched.command = line.clone();
        terminal.update(ctx, |view, ctx| {
            view.set_ssh_profile_launch(launched);
            view.execute_command_or_set_pending(&line, ctx);
        });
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
        let control_path = tracked.connection.control_path.clone();
        let args = control_args(&control_path, operation, Some(&forward));
        let _ = ctx.spawn(async move { run_ssh(&args) }, move |me, succeeded, ctx| {
            me.on_forward_changed(id, control_path, forward, operation, succeeded, ctx);
        });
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

/// Whether output ends in what looks like a shell's prompt.
fn looks_like_prompt(output: &[u8]) -> bool {
    super::shell_prompt::bytes_look_like_shell_prompt(output)
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
