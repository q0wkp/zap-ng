// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The zmx sessions of this computer and of the hosts of SSH profiles, as the session
//! toolbar and the profile tree list them: listing them, ending one, detaching its
//! clients, and making a new one of a terminal of this computer. A host is reached over the
//! live connection of one of its tabs when there is one, through its control socket, so that
//! nothing is asked again; otherwise ssh connects as a session of the profile would, with
//! ssh's questions shown in ZapNG's dialogs. A host reached by an `ssh` typed inside an SSH
//! session is reached through the SSH extension of the host that `ssh` runs on.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::process::{Output, Stdio};

use ::remote_server::manager::RemoteServerManager;
use ::remote_server::nested;
use command::blocking::Command;
use warp_core::SessionId;
use warpui::{AppContext, Entity, ModelContext, SingletonEntity};
use zap_ng_ssh_manager::profiles::{Launch, Profile, control_command_args, remote_command};

use super::connection::{command_options, login_as};
use super::{SshAskpass, SshProfiles, SshSessions};
use crate::terminal::model::session::Sessions;
use crate::terminal::zmx::{self, SessionInfo};

/// Whose zmx sessions are meant.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ZmxHost {
    /// This computer's.
    Local,
    /// The host of the SSH profile of that id.
    Profile(String),
    /// The host that an `ssh` typed inside an SSH session reached, by the session of the shell
    /// it logged in to.
    Further(SessionId),
}

impl ZmxHost {
    /// The login shell's session on a further host; `None` for any other host.
    pub fn further_login(&self) -> Option<SessionId> {
        match self {
            Self::Further(login) => Some(*login),
            Self::Local | Self::Profile(_) => None,
        }
    }
}

/// A zmx session the user chose in a terminal's own menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZmxChoice {
    /// The login shell's session on the further host it is of; `None` for a session of the host
    /// of the terminal's tab, or of this computer.
    pub further_login: Option<SessionId>,
    pub session: String,
}

/// The zmx sessions that a terminal's own menus offer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZmxMenuSessions {
    /// The login shell's session on the further host they are of; `None` for sessions of the
    /// host of the terminal's tab, or of this computer.
    pub further_login: Option<SessionId>,
    /// The name of their host, where the terminal has a shell on more than one.
    pub host_name: Option<String>,
    pub names: Vec<String>,
}

/// How the commands reach the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZmxRoute {
    Local,
    /// Over the live connection listening at this control socket.
    Socket(String),
    /// Through an ssh of its own: its arguments, before the command, and its environment.
    Ssh {
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    /// Over the connection listening at this socket, which is first made with these
    /// arguments and environment when none listens there: the toolbar's own connection for a
    /// tab whose `ssh` names no socket.
    Master {
        socket: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    /// Over the connection of an `ssh` typed inside an SSH session, listening at the socket of
    /// this name on the host that `ssh` runs on.
    Further(PathBuf),
}

/// What is known of a host's sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZmxListing {
    /// Never listed yet.
    Loading,
    Loaded(Vec<SessionInfo>),
    /// Listing failed, for this reason, as shown to the user.
    Failed(String),
}

/// What the user did to a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZmxOperation {
    Kill,
    Detach,
    /// Moved one terminal's client to the session.
    Switch,
    /// Detached one terminal's client from the session.
    DetachClient,
}

/// Why a command that was to run on a host failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandFailure {
    /// The command's exit status; `None` where none was run.
    pub status: Option<i32>,
    /// As shown to the user.
    pub message: String,
}

impl From<String> for CommandFailure {
    fn from(message: String) -> Self {
        Self {
            status: None,
            message,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZmxHostState {
    pub listing: ZmxListing,
    /// Whether a listing is under way; the last one stays shown meanwhile.
    pub refreshing: bool,
    /// Why the last change to a session failed, until the next listing.
    pub failure: Option<String>,
    /// The sessions a change is under way for.
    pub busy: Vec<String>,
}

impl Default for ZmxHostState {
    fn default() -> Self {
        Self {
            listing: ZmxListing::Loading,
            refreshing: false,
            failure: None,
            busy: Vec::new(),
        }
    }
}

impl ZmxHostState {
    pub fn sessions(&self) -> &[SessionInfo] {
        match &self.listing {
            ZmxListing::Loaded(sessions) => sessions,
            _ => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZmxSessionsEvent {
    /// What is known of the host's sessions changed.
    Changed(ZmxHost),
    /// A change to a session ended.
    Finished {
        host: ZmxHost,
        name: String,
        operation: ZmxOperation,
        result: Result<(), CommandFailure>,
    },
}

#[derive(Default)]
pub struct ZmxSessions {
    hosts: HashMap<ZmxHost, ZmxHostState>,
    /// Counts the listings of each host, so that an older one arriving late is dropped.
    generations: HashMap<ZmxHost, u64>,
    /// The sessions on further hosts that count as served by the SSH extension.
    #[cfg(test)]
    pub served_in_test: std::collections::HashSet<SessionId>,
    /// The commands run, with the host each was for and the way it went.
    #[cfg(test)]
    pub asked_in_test: Vec<(ZmxHost, ZmxRoute, String)>,
}

impl Entity for ZmxSessions {
    type Event = ZmxSessionsEvent;
}

impl SingletonEntity for ZmxSessions {}

/// The route to the host of the SSH session `login` of `sessions`, reached by an `ssh` typed
/// inside another SSH session, while its SSH extension is connected, and that of the host the
/// `ssh` runs on. `None` also for any other session.
pub fn route_to_further_host(
    sessions: &Sessions,
    login: SessionId,
    app: &AppContext,
) -> Option<ZmxRoute> {
    let socket = sessions.further_ssh_socket(login)?;
    #[cfg(test)]
    if ZmxSessions::as_ref(app).served_in_test.contains(&login) {
        return Some(ZmxRoute::Further(socket));
    }
    let is_served = RemoteServerManager::as_ref(app)
        .client_for_session(login)
        .is_some_and(|client| !client.is_disconnected());
    let is_reached = || nested::route_for(&socket).is_some_and(|route| route.client().is_some());
    (is_served && is_reached()).then_some(ZmxRoute::Further(socket))
}

/// The output of a command that ran on a host, or why it failed. It blocks.
fn run(route: &ZmxRoute, command: &str) -> Result<String, CommandFailure> {
    let mut process = match route {
        ZmxRoute::Local => {
            let mut process = Command::new("sh");
            process.arg("-c").arg(command);
            process
        }
        ZmxRoute::Socket(socket) => {
            // Without its socket, ssh would try a host named as the placeholder after it.
            if !super::session::socket_file(socket).exists() {
                return Err(crate::t!("ssh-profiles-zmx-connection-closed").into());
            }
            let mut process = Command::new("ssh");
            process.args(control_command_args(socket, command));
            process
        }
        ZmxRoute::Ssh { args, env } => {
            let mut process = Command::new("ssh");
            process.args(args).arg(command).envs(env.iter().cloned());
            process
        }
        ZmxRoute::Master { socket, args, env } => {
            super::session::ensure_master(socket, args, env)?;
            let mut process = Command::new("ssh");
            process.args(control_command_args(socket, command));
            process
        }
        // It goes through no process of this computer: `run_in_background` runs it.
        ZmxRoute::Further(_) => {
            return Err(crate::t!("ssh-profiles-zmx-command-failed").into());
        }
    };
    let output = process
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    read_output(output)
}

/// Runs `command` on the further host behind `socket`. Where the host its `ssh` runs on is not
/// connected, nothing runs: it never falls back to another host.
async fn run_on_further_host(socket: PathBuf, command: &str) -> Result<String, CommandFailure> {
    let closed = || CommandFailure::from(crate::t!("ssh-profiles-zmx-connection-closed"));
    let route = nested::route_for(&socket).ok_or_else(closed)?;
    let output = route
        .run(command, futures::io::empty(), nested::COMMAND_TIMEOUT)
        .await
        .map_err(|error| {
            log::warn!("zmx: a command did not run on a further host: {error}");
            closed()
        })?;
    if output.status.code() == Some(nested::CONNECTION_LOST_EXIT_CODE) {
        return Err(closed());
    }
    read_output(output)
}

/// What a command printed, or why it failed, by its exit status.
fn read_output(output: Output) -> Result<String, CommandFailure> {
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let status = output.status.code();
    let message = if status == Some(zmx::NOT_INSTALLED_STATUS) {
        crate::t!("ssh-profiles-zmx-not-installed")
    } else {
        zmx::error_line(&String::from_utf8_lossy(&output.stderr))
    };
    Err(CommandFailure { status, message })
}

/// Runs `command` off the main thread: ssh may wait for a question to be answered.
async fn run_in_background(route: ZmxRoute, command: String) -> Result<String, CommandFailure> {
    if let ZmxRoute::Further(socket) = route {
        return run_on_further_host(socket, &command).await;
    }
    tokio::task::spawn_blocking(move || run(&route, &command))
        .await
        .unwrap_or_else(|error| Err(error.to_string().into()))
}

/// Checks that this computer's zmx can serve a PTY it is given, and returns the names of its
/// sessions; the error is shown to the user.
pub async fn local_sessions_for_move() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(|| {
        let output = Command::new("sh")
            .arg("-c")
            .arg(zmx::move_check_command())
            .stdin(Stdio::null())
            .output()
            .map_err(|error| error.to_string())?;
        match output.status.code() {
            Some(0) => Ok(zmx::parse_session_names(&String::from_utf8_lossy(
                &output.stdout,
            ))),
            Some(zmx::NOT_INSTALLED_STATUS) => Err(crate::t!("ssh-profiles-zmx-not-installed")),
            Some(zmx::PTY_FD_UNSUPPORTED_STATUS) => Err(crate::t!("terminal-zmx-move-unsupported")),
            _ => Err(crate::t!("ssh-profiles-zmx-command-failed")),
        }
    })
    .await
    .unwrap_or_else(|error| Err(error.to_string()))
}

/// Makes the new session `name` (a full name) on this computer serve the PTY whose master
/// `pty` is, with the processes already on it; the error is shown to the user.
pub async fn create_local_session_on_pty(pty: OwnedFd, name: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let fd = pty.as_raw_fd();
        let mut process = Command::new("sh");
        process
            .arg("-c")
            .arg(zmx::create_on_pty_command(&name))
            .stdin(Stdio::null());
        // SAFETY: only async-signal-safe calls run between fork and exec.
        unsafe {
            process.pre_exec(move || {
                if fd == 3 {
                    if libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                } else if libc::dup2(fd, 3) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // The other terminals' PTYs are not close-on-exec, and a zmx daemon that kept
                // one would keep its shell from ever seeing the terminal close.
                close_fds_from(4);
                Ok(())
            });
        }
        let output = process.output().map_err(|error| error.to_string())?;
        drop(pty);
        if output.status.success() {
            return Ok(());
        }
        if output.status.code() == Some(zmx::NOT_INSTALLED_STATUS) {
            return Err(crate::t!("ssh-profiles-zmx-not-installed"));
        }
        log::warn!(
            "zmx create --pty-fd failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Err(crate::t!("ssh-profiles-zmx-command-failed"))
    })
    .await
    .unwrap_or_else(|error| Err(error.to_string()))
}

/// Closes every file descriptor from `first` on, in a child between fork and exec.
fn close_fds_from(first: libc::c_int) {
    #[cfg(target_os = "linux")]
    // SAFETY: close_range takes no pointers.
    if unsafe {
        libc::syscall(
            libc::SYS_close_range,
            first as libc::c_uint,
            libc::c_uint::MAX,
            0,
        )
    } == 0
    {
        return;
    }
    // SAFETY: getdtablesize and close take no pointers.
    let end = unsafe { libc::getdtablesize() };
    for fd in first..end {
        unsafe {
            libc::close(fd);
        }
    }
}

/// Whether zmx is installed on this computer, where the commands look for it.
pub fn installed_locally() -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    let extra = [
        format!("{home}/.local/bin"),
        "/usr/local/bin".to_string(),
        "/opt/homebrew/bin".to_string(),
        "/home/linuxbrew/.linuxbrew/bin".to_string(),
    ];
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(extra.iter().map(std::path::PathBuf::from))
        .any(|directory| directory.join("zmx").is_file())
}

impl ZmxSessions {
    pub fn new(_ctx: &mut ModelContext<Self>) -> Self {
        Self::default()
    }

    pub fn state(&self, host: &ZmxHost) -> Option<&ZmxHostState> {
        self.hosts.get(host)
    }

    /// How to reach the host of `profile`: over the live connection of one of its tabs,
    /// or else with an ssh of its own, whose questions ZapNG's dialogs ask.
    pub fn route_to_profile(
        profile: &Profile,
        ctx: &mut ModelContext<Self>,
    ) -> Result<ZmxRoute, String> {
        if let Some(socket) = SshSessions::as_ref(ctx).open_socket_of_profile(&profile.id, ctx) {
            return Ok(ZmxRoute::Socket(socket));
        }
        let (command, launch) = {
            let profiles = SshProfiles::as_ref(ctx);
            let document = profiles.document();
            let resolved = document.resolve(profile);
            let user = login_as(&resolved, None);
            let options = command_options(document, &resolved, user.as_deref());
            // The command itself is put after these arguments when it runs.
            let command = remote_command(
                document,
                profiles.builtins(),
                &resolved,
                user.clone(),
                &options,
                "",
            )
            .map_err(|error| error.to_string())?;
            let mut launch = Launch::new(document, &resolved, user.as_deref().unwrap_or_default());
            launch.ssh_args = command.args.clone();
            (command, launch)
        };
        let mut args = command.args;
        // `remote_command` ended the arguments with the (empty) command.
        args.pop();
        let mut env =
            SshAskpass::handle(ctx).update(ctx, |askpass, _| askpass.start_launch(launch));
        if env.is_empty() {
            // Without the dialogs nobody can answer: ssh is to fail where it would ask.
            args.splice(0..0, ["-o".to_string(), "BatchMode=yes".to_string()]);
        }
        env.extend(command.env);
        Ok(ZmxRoute::Ssh { args, env })
    }

    /// Lists the sessions of `host` anew, reached by `route`. What failed before is
    /// forgotten.
    pub fn refresh(&mut self, host: ZmxHost, route: ZmxRoute, ctx: &mut ModelContext<Self>) {
        self.hosts.entry(host.clone()).or_default().failure = None;
        self.list(host, route, ctx);
    }

    fn list(&mut self, host: ZmxHost, route: ZmxRoute, ctx: &mut ModelContext<Self>) {
        #[cfg(test)]
        self.asked_in_test
            .push((host.clone(), route.clone(), zmx::list_details_command()));
        let generation = {
            let generation = self.generations.entry(host.clone()).or_default();
            *generation += 1;
            *generation
        };
        self.hosts.entry(host.clone()).or_default().refreshing = true;
        ctx.emit(ZmxSessionsEvent::Changed(host.clone()));
        let _ = ctx.spawn(
            run_in_background(route, zmx::list_details_command()),
            move |me, result, ctx| {
                if me.generations.get(&host) != Some(&generation) {
                    return;
                }
                let state = me.hosts.entry(host.clone()).or_default();
                state.refreshing = false;
                state.listing = match result {
                    Ok(output) => {
                        let mut sessions = zmx::parse_session_list(&output);
                        sessions.sort_by(|a, b| a.name.cmp(&b.name));
                        ZmxListing::Loaded(sessions)
                    }
                    Err(failure) => ZmxListing::Failed(failure.message),
                };
                ctx.emit(ZmxSessionsEvent::Changed(host));
            },
        );
    }

    /// How to reach `host`: this computer directly, the host of a profile as
    /// `route_to_profile` says.
    pub fn route_to(host: &ZmxHost, ctx: &mut ModelContext<Self>) -> Result<ZmxRoute, String> {
        match host {
            ZmxHost::Local => Ok(ZmxRoute::Local),
            ZmxHost::Profile(id) => {
                let profile = SshProfiles::as_ref(ctx)
                    .find(id)
                    .cloned()
                    .ok_or_else(|| crate::t!("ssh-profiles-zmx-command-failed"))?;
                Self::route_to_profile(&profile, ctx)
            }
            // Only the terminal whose `ssh` reached the host has a way to it.
            ZmxHost::Further(_) => Err(crate::t!("ssh-profiles-zmx-connection-closed")),
        }
    }

    /// Forgets the sessions of `host`, which is not reached any more.
    pub fn forget(&mut self, host: &ZmxHost) {
        self.hosts.remove(host);
        *self.generations.entry(host.clone()).or_default() += 1;
    }

    /// Lists the sessions of `host` anew, reaching it as `route_to` says.
    pub fn refresh_host(&mut self, host: ZmxHost, ctx: &mut ModelContext<Self>) {
        match Self::route_to(&host, ctx) {
            Ok(route) => self.refresh(host, route, ctx),
            Err(error) => {
                let state = self.hosts.entry(host.clone()).or_default();
                state.refreshing = false;
                state.listing = ZmxListing::Failed(error);
                ctx.emit(ZmxSessionsEvent::Changed(host));
            }
        }
    }

    /// Ends the session `name` of `host`, reaching it as `route_to` says.
    pub fn kill_on(&mut self, host: ZmxHost, name: &str, ctx: &mut ModelContext<Self>) {
        match Self::route_to(&host, ctx) {
            Ok(route) => self.kill(host, route, name, ctx),
            Err(error) => self.fail(host, error, ctx),
        }
    }

    /// Detaches every client of the session `name` of `host`, reaching it as `route_to`
    /// says.
    pub fn detach_on(&mut self, host: ZmxHost, name: &str, ctx: &mut ModelContext<Self>) {
        match Self::route_to(&host, ctx) {
            Ok(route) => self.detach(host, route, name, ctx),
            Err(error) => self.fail(host, error, ctx),
        }
    }

    fn fail(&mut self, host: ZmxHost, error: String, ctx: &mut ModelContext<Self>) {
        self.hosts.entry(host.clone()).or_default().failure = Some(error);
        ctx.emit(ZmxSessionsEvent::Changed(host));
    }

    /// Ends the session `name` of `host`.
    pub fn kill(
        &mut self,
        host: ZmxHost,
        route: ZmxRoute,
        name: &str,
        ctx: &mut ModelContext<Self>,
    ) {
        let command = zmx::kill_session_command(name);
        self.change(host, route, name, ZmxOperation::Kill, command, ctx);
    }

    /// Detaches every client from the session `name` of `host`.
    pub fn detach(
        &mut self,
        host: ZmxHost,
        route: ZmxRoute,
        name: &str,
        ctx: &mut ModelContext<Self>,
    ) {
        let command = zmx::detach_session_command(name);
        self.change(host, route, name, ZmxOperation::Detach, command, ctx);
    }

    /// Moves the client `client` of the session `current` of `host` to the session `target`,
    /// by the id zmx reported to that client's terminal.
    pub fn switch_client(
        &mut self,
        host: ZmxHost,
        route: ZmxRoute,
        current: &str,
        client: &str,
        target: &str,
        ctx: &mut ModelContext<Self>,
    ) {
        // Why it failed is only told by the event, as for a client that is detached.
        let command = zmx::switch_client_command(current, client, target);
        self.change(host, route, target, ZmxOperation::Switch, command, ctx);
    }

    /// Detaches the client `client` alone from the session `current` of `host`, by the id zmx
    /// reported to that client's terminal. Why it failed is only told by the event.
    pub fn detach_client(
        &mut self,
        host: ZmxHost,
        route: ZmxRoute,
        current: &str,
        client: &str,
        ctx: &mut ModelContext<Self>,
    ) {
        let command = zmx::detach_client_command(current, client);
        self.change(
            host,
            route,
            current,
            ZmxOperation::DetachClient,
            command,
            ctx,
        );
    }

    fn change(
        &mut self,
        host: ZmxHost,
        route: ZmxRoute,
        name: &str,
        operation: ZmxOperation,
        command: String,
        ctx: &mut ModelContext<Self>,
    ) {
        #[cfg(test)]
        self.asked_in_test
            .push((host.clone(), route.clone(), command.clone()));
        let name = name.to_string();
        let state = self.hosts.entry(host.clone()).or_default();
        state.failure = None;
        if !state.busy.contains(&name) {
            state.busy.push(name.clone());
        }
        ctx.emit(ZmxSessionsEvent::Changed(host.clone()));
        let route_again = route.clone();
        let _ = ctx.spawn(run_in_background(route, command), move |me, result, ctx| {
            let state = me.hosts.entry(host.clone()).or_default();
            state.busy.retain(|busy| *busy != name);
            if let Err(failure) = &result
                && !matches!(operation, ZmxOperation::Switch | ZmxOperation::DetachClient)
            {
                state.failure = Some(failure.message.clone());
            }
            ctx.emit(ZmxSessionsEvent::Finished {
                host: host.clone(),
                name,
                operation,
                result: result.map(|_| ()),
            });
            // What changed shows in the next listing; a failure stays shown above it.
            me.list(host, route_again, ctx);
        });
    }

    /// Puts what a test shows in place of a listing; a listing under way is dropped.
    #[cfg(any(test, feature = "integration_tests"))]
    pub fn set_state_for_test(
        &mut self,
        host: ZmxHost,
        state: ZmxHostState,
        ctx: &mut ModelContext<Self>,
    ) {
        *self.generations.entry(host.clone()).or_default() += 1;
        self.hosts.insert(host.clone(), state);
        ctx.emit(ZmxSessionsEvent::Changed(host));
    }
}

#[cfg(test)]
#[path = "zmx_sessions_tests.rs"]
mod tests;
