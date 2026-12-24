// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use ::remote_server::manager::{RemoteServerManager, RemoteServerManagerEvent};
use ::remote_server::setup::{
    PreinstallCheckResult, PreinstallStatus, RemoteLibc, RemotePlatform, UnsupportedReason,
};
use instant::Instant;
use remote_server::auth::RemoteServerAuthContext;
use remote_server::transport::Error;
use settings::Setting;
use warp_core::{SessionId, send_telemetry_from_ctx};
use warp_features::FeatureFlag;
use warpui::{Entity, ModelContext, ModelHandle, SingletonEntity, WeakModelHandle};

use super::pty_controller::{EventLoopSender, PtyController};
use crate::TelemetryEvent;
use crate::auth::AuthStateProvider;
use crate::remote_server::auth_context::server_api_auth_context;
use crate::remote_server::ssh_transport::{RelayEnd, ServerChoice, SshTransport};
use crate::settings::{PrivacySettings, SshExtensionChoice, SshSettings, ssh_extension_host_key};
// ZapNG Wave 3-1:`ServerApiProvider` 不再被本文件使用 — `auth_client`
// 调用点随 AuthClient 一同物理删。
use crate::terminal::model::session::{IsSSHWrapperSession, SessionInfo};
use crate::terminal::model_events::{AnsiHandlerEvent, ModelEvent, ModelEventDispatcher};
use crate::terminal::warpify::settings::{SshExtensionInstallMode, WarpifySettings};

/// Per-SSH-init state machine. Encoding the state as an enum makes invalid
/// transitions unrepresentable and ensures the `SessionInfo` stash cannot be
/// accessed after it has been consumed.
///
/// Every active state carries `setup_start` so that the total setup duration
/// can be measured when the flow reaches `SessionConnected`.
enum SshInitState {
    Idle,
    /// Stash held, `check_binary` in flight.
    AwaitingCheck {
        session_info: SessionInfo,
        transport: SshTransport,
        setup_start: Instant,
    },
    /// Stash held, choice block showing.
    AwaitingUserChoice {
        session_info: SessionInfo,
        transport: SshTransport,
        setup_start: Instant,
    },
    /// Stash held, `install_binary` in flight.
    /// `for_update` is `true` when reinstalling over an existing install
    /// (auto-update path) and `false` for a fresh install.
    AwaitingInstall {
        session_id: SessionId,
        session_info: SessionInfo,
        transport: SshTransport,
        setup_start: Instant,
        #[allow(dead_code)]
        for_update: bool,
    },
    /// Stash held, `connect_session` in flight. Bootstrap is flushed only
    /// once `SessionConnected` arrives (or on connection failure).
    AwaitingConnect {
        session_id: SessionId,
        session_info: SessionInfo,
        setup_start: Instant,
    },
}

/// Per-pane orchestrator that defers the bootstrap script write for SSH sessions,
/// checks for the remote-server binary, and presents a two-option choice block when the binary is missing.
///
/// Uses a [`WeakModelHandle`] back to [`PtyController`] to avoid preventing
/// `PtyController` from being deallocated.
pub struct RemoteServerController<T: EventLoopSender> {
    pty_controller: WeakModelHandle<PtyController<T>>,
    model_event_dispatcher: ModelHandle<ModelEventDispatcher>,
    state: SshInitState,
    /// Whether the binary was installed during this setup flow.
    did_install: bool,
    /// Detected remote platform from the binary check phase, used for telemetry.
    remote_platform: Option<RemotePlatform>,
    /// Outcome of the preinstall check from the binary check phase,
    /// used for telemetry on the supported path.
    preinstall_check: Option<PreinstallCheckResult>,
    /// Which server the current SSH connection's transports settled on.
    server_choice: ServerChoice,
    /// The SSH wrapper sessions the extension serves in this pane, each with the ControlMaster
    /// socket of its connection and the server that one settled on: the first host's, and
    /// those of the hosts behind it.
    connected_ssh: HashMap<SessionId, (PathBuf, ServerChoice)>,
    /// The subshells of other users of the host (`sudo -s`, `su`) that are served through a
    /// relay, each with the command that starts its user's proxy from its shell.
    relayed_sessions: HashMap<SessionId, String>,
    /// ZapNG: the sessions of this pane that an `ssh` typed inside another SSH session
    /// started, each with what connects it again.
    nested_hops: HashMap<SessionId, NestedHop>,
}

/// ZapNG: how a session on a further host is connected to its SSH extension.
struct NestedHop {
    /// The session of the shell the `ssh` was typed in.
    parent: SessionId,
    /// The name of the connection's ControlMaster socket (`remote_server::nested`).
    socket_path: PathBuf,
    warp_owns_control_master: bool,
}

/// What a subshell prints before the path of the extension's binary that its user can run.
const CAN_RUN_MARKER: &str = "ZAPNG_CAN_RUN=";

/// A subshell under another user of the host than the SSH session's.
struct OtherUserSubshell {
    /// The ControlMaster socket of the SSH connection it runs in.
    control_socket: PathBuf,
    user: String,
    shell_type: String,
    shell_path: Option<String>,
}

impl<T: EventLoopSender> Entity for RemoteServerController<T> {
    type Event = ();
}

impl<T: EventLoopSender> RemoteServerController<T> {
    pub fn new(
        pty_controller: WeakModelHandle<PtyController<T>>,
        model_event_dispatcher: ModelHandle<ModelEventDispatcher>,
        ctx: &mut ModelContext<Self>,
    ) -> Self {
        ctx.subscribe_to_model(&model_event_dispatcher, |me, _, event, ctx| match event {
            ModelEvent::SshInitShell {
                pending_session_info,
            } => {
                me.on_ssh_init_shell_requested(pending_session_info.as_ref().clone(), ctx);
            }
            ModelEvent::Handler(AnsiHandlerEvent::Bootstrapped {
                session_id,
                is_subshell: true,
            }) => me.on_subshell_bootstrapped(*session_id, ctx),
            ModelEvent::Handler(AnsiHandlerEvent::Precmd) => me.drop_ended_relays(ctx),
            _ => {}
        });

        let mgr = RemoteServerManager::handle(ctx);
        ctx.subscribe_to_model(&mgr, |me, _, event, ctx| match event {
            RemoteServerManagerEvent::BinaryCheckComplete {
                session_id,
                result,
                remote_platform,
                preinstall_check,
                has_old_binary,
            } => {
                me.remote_platform = remote_platform.clone();
                me.preinstall_check = preinstall_check.clone();
                me.on_binary_check_complete(
                    *session_id,
                    result.clone(),
                    preinstall_check.clone(),
                    *has_old_binary,
                    ctx,
                );
            }
            RemoteServerManagerEvent::BinaryInstallComplete {
                session_id,
                result,
                install_source: _,
            } => {
                me.on_binary_install_complete(*session_id, result.clone(), ctx);
            }
            RemoteServerManagerEvent::SessionConnected { session_id, .. } => {
                me.on_session_connected(*session_id, ctx);
                me.on_nested_parent_changed(*session_id, ctx);
            }
            RemoteServerManagerEvent::SessionConnectionFailed { session_id, .. } => {
                me.relayed_sessions.remove(session_id);
                me.on_session_connection_failed(*session_id, ctx);
            }
            RemoteServerManagerEvent::SessionDeregistered { session_id } => {
                me.relayed_sessions.remove(session_id);
                me.connected_ssh.remove(session_id);
                if me.nested_hops.remove(session_id).is_some() {
                    ::remote_server::nested::forget_hop(*session_id);
                }
                me.on_nested_parent_changed(*session_id, ctx);
            }
            RemoteServerManagerEvent::SessionDisconnected {
                session_id,
                exit_status,
                ..
            } => {
                me.on_nested_hop_disconnected(*session_id, exit_status.as_ref());
                me.on_nested_parent_changed(*session_id, ctx);
            }
            RemoteServerManagerEvent::SessionReconnected { session_id, .. } => {
                me.on_nested_parent_changed(*session_id, ctx);
            }
            RemoteServerManagerEvent::SessionConnecting { .. }
            | RemoteServerManagerEvent::HostConnected { .. }
            | RemoteServerManagerEvent::HostDisconnected { .. }
            | RemoteServerManagerEvent::RemoteAgentContextSnapshot { .. }
            | RemoteServerManagerEvent::NavigatedToDirectory { .. }
            | RemoteServerManagerEvent::RepoMetadataSnapshot { .. }
            | RemoteServerManagerEvent::RepoMetadataUpdated { .. }
            | RemoteServerManagerEvent::RepoMetadataDirectoryLoaded { .. }
            | RemoteServerManagerEvent::BufferUpdated { .. }
            | RemoteServerManagerEvent::CodebaseIndexStatusesSnapshot { .. }
            | RemoteServerManagerEvent::CodebaseIndexStatusUpdated { .. }
            | RemoteServerManagerEvent::SetupStateChanged { .. }
            | RemoteServerManagerEvent::ClientRequestFailed { .. }
            | RemoteServerManagerEvent::ServerMessageDecodingError { .. }
            | RemoteServerManagerEvent::BufferConflictDetected { .. }
            | RemoteServerManagerEvent::DiffStateSnapshotReceived { .. }
            | RemoteServerManagerEvent::DiffStateMetadataUpdateReceived { .. }
            | RemoteServerManagerEvent::DiffStateFileDeltaReceived { .. }
            | RemoteServerManagerEvent::GetBranchesResponse { .. }
            | RemoteServerManagerEvent::CommitChainResponse { .. }
            | RemoteServerManagerEvent::GitPushResponse { .. }
            | RemoteServerManagerEvent::CreatePrResponse { .. }
            | RemoteServerManagerEvent::GetCommittedBranchFilesResponse { .. }
            | RemoteServerManagerEvent::GitStatusPushReceived { .. }
            | RemoteServerManagerEvent::GitHubPrInfoPushReceived { .. }
            | RemoteServerManagerEvent::GitHubRepositoryInfoPushReceived { .. } => {}
        });

        Self {
            pty_controller,
            model_event_dispatcher,
            state: SshInitState::Idle,
            did_install: false,
            remote_platform: None,
            preinstall_check: None,
            server_choice: Default::default(),
            connected_ssh: HashMap::new(),
            relayed_sessions: HashMap::new(),
            nested_hops: HashMap::new(),
        }
    }

    /// ZapNG: whether the SSH session `info` describes, started by an `ssh` typed in the
    /// shell of the session `parent`, can be given the SSH extension through that
    /// session's. It can when `parent` is a session of this pane around the new one, which
    /// keeps a shell from naming a connection that is not its own, and when the extension
    /// serving `parent` has tunnels. The hop is recorded then.
    fn accept_nested_hop(
        &mut self,
        parent: SessionId,
        info: &SessionInfo,
        socket_path: &std::path::Path,
        warp_owns_control_master: bool,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let sessions = self.model_event_dispatcher.as_ref(ctx).sessions().clone();
        let path = sessions.read(ctx, |sessions, _| {
            let around = info
                .spawning_session_id
                .map(|spawning| sessions.sessions_around(spawning))
                .unwrap_or_default();
            if !around.contains(&parent) {
                return None;
            }
            // From the outermost session inwards, the hosts the sessions are on.
            let mut path: Vec<String> = Vec::new();
            for session in around.iter().rev().filter_map(|id| sessions.get(*id)) {
                let hostname = session.hostname();
                if !session.is_local() && path.last().map(String::as_str) != Some(hostname) {
                    path.push(hostname.to_owned());
                }
            }
            path.push(info.hostname.clone());
            Some(path)
        });
        let Some(path) = path else {
            log::warn!(
                "An ssh named session {parent:?}, which is not around it: session={:?}",
                info.session_id
            );
            return false;
        };
        let client = RemoteServerManager::as_ref(ctx)
            .client_for_session(parent)
            .filter(|client| client.supports_tunnels())
            .cloned();
        let Some(client) = client else {
            return false;
        };
        ::remote_server::nested::set_parent_client(parent, Some(client));
        ::remote_server::nested::record_hop(info.session_id, parent, path);
        self.nested_hops.insert(
            info.session_id,
            NestedHop {
                parent,
                socket_path: socket_path.to_owned(),
                warp_owns_control_master,
            },
        );
        true
    }

    /// ZapNG: a hop whose tunnel was lost with the connection it goes through waits for
    /// that connection.
    fn on_nested_hop_disconnected(
        &mut self,
        session_id: SessionId,
        exit_status: Option<&::remote_server::manager::RemoteServerExitStatus>,
    ) {
        if !self.nested_hops.contains_key(&session_id) {
            return;
        }
        let lost_with_parent = exit_status.and_then(|status| status.code)
            == Some(::remote_server::nested::CONNECTION_LOST_EXIT_CODE);
        ::remote_server::nested::set_hop_blocked(session_id, lost_with_parent);
    }

    /// ZapNG: the connection of a session changed. The hops that go through it get its
    /// client, or lose it; one that waited for it is connected again once it is back. That
    /// hop's own connection then does the same for the hops behind it, so a chain comes
    /// back from the first host outwards.
    fn on_nested_parent_changed(&mut self, changed: SessionId, ctx: &mut ModelContext<Self>) {
        if self.nested_hops.is_empty() {
            return;
        }
        let mut reconnect = Vec::new();
        {
            let mgr = RemoteServerManager::as_ref(ctx);
            for (session_id, hop) in &self.nested_hops {
                if *session_id == changed {
                    continue;
                }
                let client = mgr
                    .client_for_session(hop.parent)
                    .filter(|client| client.supports_tunnels())
                    .cloned();
                let parent_is_back = client.is_some();
                ::remote_server::nested::set_parent_client(hop.parent, client);
                let waits =
                    ::remote_server::nested::hop(*session_id).is_some_and(|hop| hop.blocked);
                if parent_is_back
                    && waits
                    && matches!(
                        mgr.session(*session_id),
                        Some(::remote_server::manager::RemoteSessionState::Disconnected)
                    )
                {
                    reconnect.push((
                        *session_id,
                        hop.socket_path.clone(),
                        hop.warp_owns_control_master,
                    ));
                }
            }
        }
        for (session_id, socket_path, warp_owns_control_master) in reconnect {
            log::info!("Connecting again through the parent host: session={session_id:?}");
            ::remote_server::nested::set_hop_blocked(session_id, false);
            self.connect_session_for_current_identity(
                session_id,
                socket_path,
                warp_owns_control_master,
                ctx,
            );
        }
    }

    /// A subshell was initialized. One under the user of a session around it already
    /// shares that session's connection (`ModelEventDispatcher`). One under another user of
    /// the same host (`sudo -s`, `su`) needs a server that runs as that user. Nothing is
    /// installed for it: the server runs from that user's own install where there is one,
    /// else from the login user's where that user can run it, else from a copy of the login
    /// user's that the relay keeps outside the home directory for as long as it runs.
    fn on_subshell_bootstrapped(&mut self, session_id: SessionId, ctx: &mut ModelContext<Self>) {
        if !FeatureFlag::SshRemoteServer.is_enabled() {
            return;
        }
        let sessions = self.model_event_dispatcher.as_ref(ctx).sessions().clone();
        let ssh_session = sessions.as_ref(ctx).ssh_wrapper_session_of(session_id);
        let Some((ssh_session, (control_socket, server_choice))) =
            ssh_session.and_then(|session| {
                Some((
                    session.clone(),
                    self.connected_ssh.get(&session.id())?.clone(),
                ))
            })
        else {
            return;
        };
        let subshell = sessions.read(ctx, |sessions, ctx| {
            let manager = RemoteServerManager::as_ref(ctx);
            let session = sessions.get(session_id)?;
            session.subshell_info().as_ref()?;
            // Not one that shares a connection, and only inside the session served here.
            if manager.session(session_id).is_some()
                || manager.client_for_session(ssh_session.id()).is_none()
            {
                return None;
            }
            if ssh_session.user() == session.user() {
                return None;
            }
            Some((
                ssh_session.home_dir()?.to_owned(),
                session.user().to_owned(),
                session.shell().shell_type().name().to_owned(),
                session.shell().shell_path().clone(),
            ))
        });
        let Some((login_home, user, shell_type, shell_path)) = subshell else {
            return;
        };

        // An `ssh` to a further host may have settled on another since.
        self.server_choice = server_choice;
        let auth_context = self.build_auth_context(ctx);
        let Some(binary) = self
            .new_transport(control_socket.clone(), auth_context, false)
            .own_server_binary(&login_home)
        else {
            return;
        };
        let subshell = OtherUserSubshell {
            control_socket,
            user,
            shell_type,
            shell_path,
        };
        // `None`: the user has no install, and the login user's home directory is closed
        // to it.
        let find = move |me: &mut Self, binary, ctx: &mut ModelContext<Self>| {
            me.relay_subshell(session_id, subshell, binary, ctx);
        };
        self.find_install_for_subshell(session_id, binary, &login_home, ctx, find);
    }

    /// Asks the subshell which install of the extension its user can run, by a command
    /// typed into it as a completion's commands are, and hands the binary to `then`: the
    /// user's own install of the version the SSH session uses, else the login user's at
    /// `login_binary` under `login_home`, else none.
    fn find_install_for_subshell(
        &mut self,
        session_id: SessionId,
        login_binary: String,
        login_home: &str,
        ctx: &mut ModelContext<Self>,
        then: impl FnOnce(&mut Self, Option<String>, &mut ModelContext<Self>) + 'static,
    ) {
        let sessions = self.model_event_dispatcher.as_ref(ctx).sessions().clone();
        let Some((executor, shell)) = sessions.read(ctx, |sessions, _| {
            Some((
                sessions.in_band_executor(session_id)?,
                sessions.get(session_id)?.shell().clone(),
            ))
        }) else {
            return;
        };
        // The user's own install comes first: the same file under its own home directory,
        // which is asked of the system, since `~` and `$HOME` are still the login user's
        // after `sudo -s`.
        let own_binary = login_binary
            .strip_prefix(login_home.trim_end_matches('/'))
            .map(|rest| format!(r#""$H"{} "#, shell_words::quote(rest)))
            .unwrap_or_default();
        let script = format!(
            r#"H=$(eval "echo ~$(id -un)"); for b in {own_binary}{}; do if [ -x "$b" ]; then echo "{CAN_RUN_MARKER}$b"; exit 0; fi; done"#,
            shell_words::quote(&login_binary)
        );
        let command = format!("sh -c {}", shell_words::quote(&script));
        ctx.spawn(
            async move { executor.execute_command(&command, &shell, None, None).await },
            move |me, result, ctx| {
                let binary = result.ok().and_then(|output| {
                    String::from_utf8_lossy(&output.stdout)
                        .lines()
                        .find_map(|line| line.trim().strip_prefix(CAN_RUN_MARKER))
                        .filter(|binary| !binary.is_empty())
                        .map(str::to_owned)
                });
                then(me, binary, ctx);
            },
        );
    }

    /// Gives the subshell a server that runs as its user: the user's proxy is started from
    /// the subshell itself and reached through a relay on the SSH connection, and the
    /// subshell gets a connection of its own to it. The proxy runs from `binary`; without
    /// one, from a copy of the login user's install that the relay keeps.
    fn relay_subshell(
        &mut self,
        session_id: SessionId,
        subshell: OtherUserSubshell,
        binary: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) {
        let OtherUserSubshell {
            control_socket,
            user,
            shell_type,
            shell_path,
        } = subshell;
        let socket = format!("/tmp/zap-ng-relay-{}/s", uuid::Uuid::new_v4().simple());
        let auth_context = self.build_auth_context(ctx);
        // The connection is the SSH session's: this transport never closes its master.
        let transport = self.new_transport(control_socket, auth_context.clone(), false);
        let copy = binary
            .is_none()
            .then(|| format!("zap-ng-ext-{}", uuid::Uuid::new_v4().simple()));
        let start_proxy = match (&binary, &copy) {
            (Some(binary), _) => transport.relayed_proxy_command(binary, &socket),
            (None, Some(copy)) => transport.relayed_proxy_command_from_copy(copy, &socket),
            (None, None) => return,
        };
        log::info!("Serving subshell {session_id:?} of another user through a relay");
        self.relayed_sessions.insert(session_id, start_proxy);

        let (started_tx, started_rx) = async_channel::unbounded();
        ctx.spawn_stream_local(
            started_rx,
            move |me, (), ctx| me.start_relayed_proxy(session_id, ctx),
            |_, _| {},
        );
        let transport = transport.through_relay(RelayEnd {
            socket,
            peer_user: user,
            started: started_tx,
            copy,
        });
        RemoteServerManager::handle(ctx).update(ctx, |mgr, ctx| {
            mgr.notify_session_bootstrapped(session_id, &shell_type, shell_path.as_deref());
            mgr.connect_session(session_id, transport, auth_context, ctx);
        });
    }

    /// The relay of `session_id` was started and waits: has the subshell start its user's
    /// proxy, by a command typed into it as a completion's commands are.
    fn start_relayed_proxy(&mut self, session_id: SessionId, ctx: &mut ModelContext<Self>) {
        let Some(command) = self.relayed_sessions.get(&session_id).cloned() else {
            return;
        };
        let sessions = self.model_event_dispatcher.as_ref(ctx).sessions().clone();
        let Some((executor, shell)) = sessions.read(ctx, |sessions, _| {
            Some((
                sessions.in_band_executor(session_id)?,
                sessions.get(session_id)?.shell().clone(),
            ))
        }) else {
            return;
        };
        ctx.spawn(
            async move { executor.execute_command(&command, &shell, None, None).await },
            move |_, result, _| {
                if let Err(error) = result {
                    log::warn!("Could not start the proxy of subshell {session_id:?}: {error:#}");
                }
            },
        );
    }

    /// A prompt was drawn. A relayed subshell that is neither the session at the prompt nor
    /// around it has ended (such a shell does not say so itself): its connection goes.
    fn drop_ended_relays(&mut self, ctx: &mut ModelContext<Self>) {
        if self.relayed_sessions.is_empty() {
            return;
        }
        let dispatcher = self.model_event_dispatcher.as_ref(ctx);
        let Some(active_session_id) = dispatcher.active_session_id() else {
            return;
        };
        let sessions = dispatcher.sessions().clone();
        let ended: Vec<SessionId> = sessions.read(ctx, |sessions, _| {
            let around_prompt = sessions.sessions_around(active_session_id);
            self.relayed_sessions
                .keys()
                .filter(|session_id| !around_prompt.contains(session_id))
                .copied()
                .collect()
        });
        if ended.is_empty() {
            return;
        }
        RemoteServerManager::handle(ctx).update(ctx, |mgr, ctx| {
            for session_id in ended {
                mgr.deregister_session(session_id, ctx);
            }
        });
    }

    /// Extracts the `SessionInfo` from the stash and writes the bootstrap
    /// script to the PTY via `PtyController::initialize_shell`.
    fn flush_stashed_bootstrap(&mut self, session_info: SessionInfo, ctx: &mut ModelContext<Self>) {
        match self.pty_controller.upgrade(ctx) {
            Some(pty) => {
                pty.update(ctx, |pty, ctx| {
                    pty.initialize_shell(&session_info, ctx);
                });
            }
            _ => {
                log::warn!("Remote server PtyController dropped before bootstrap could be flushed");
            }
        }
    }

    /// Idle -> AwaitingCheck
    fn on_ssh_init_shell_requested(&mut self, info: SessionInfo, ctx: &mut ModelContext<Self>) {
        let IsSSHWrapperSession::Yes {
            socket_path,
            external_control_master,
        } = &info.is_ssh_wrapper_session
        else {
            return;
        };
        let session_id = info.session_id;
        // ZapNG: an `ssh` typed inside an SSH session. Where its host cannot be reached
        // through that session's SSH extension, it is a plain SSH session.
        if let Some((parent, _)) = ::remote_server::nested::parse(socket_path) {
            let (socket_path, warp_owns_control_master) =
                (socket_path.clone(), !external_control_master);
            if !self.accept_nested_hop(parent, &info, &socket_path, warp_owns_control_master, ctx) {
                self.flush_stashed_bootstrap(info, ctx);
                return;
            }
        }
        let label = if info.user.is_empty() {
            info.hostname.clone()
        } else {
            format!("{}@{}", info.user, info.hostname)
        };
        RemoteServerManager::handle(ctx).update(ctx, |mgr, _| {
            mgr.set_session_label(session_id, label);
        });
        let socket_path = socket_path.clone();
        let warp_owns_control_master = !external_control_master;
        debug_assert!(matches!(self.state, SshInitState::Idle));
        match std::mem::replace(&mut self.state, SshInitState::Idle) {
            SshInitState::Idle => {}
            SshInitState::AwaitingCheck {
                session_info: old_info,
                ..
            }
            | SshInitState::AwaitingUserChoice {
                session_info: old_info,
                ..
            }
            | SshInitState::AwaitingInstall {
                session_info: old_info,
                ..
            }
            | SshInitState::AwaitingConnect {
                session_info: old_info,
                ..
            } => {
                self.flush_stashed_bootstrap(old_info, ctx);
            }
        }
        // A new SSH connection: nothing is settled yet.
        self.server_choice = Default::default();
        let transport = self.new_transport(
            socket_path,
            self.build_auth_context(ctx),
            warp_owns_control_master,
        );
        self.did_install = false;
        self.remote_platform = None;
        self.preinstall_check = None;
        self.state = SshInitState::AwaitingCheck {
            session_info: info,
            transport: transport.clone(),
            setup_start: Instant::now(),
        };
        RemoteServerManager::handle(ctx).update(ctx, |mgr, ctx| {
            mgr.check_binary(session_id, transport, ctx);
        });
    }

    fn on_binary_check_complete(
        &mut self,
        session_id: SessionId,
        result: Result<bool, Arc<Error>>,
        preinstall_check: Option<PreinstallCheckResult>,
        has_old_binary: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let SshInitState::AwaitingCheck {
            ref session_info, ..
        } = self.state
        else {
            return;
        };
        if session_info.session_id != session_id {
            return;
        }

        let SshInitState::AwaitingCheck {
            session_info,
            transport,
            setup_start,
        } = std::mem::replace(&mut self.state, SshInitState::Idle)
        else {
            unreachable!("just matched AwaitingCheck above");
        };
        if let Some(PreinstallCheckResult {
            status: PreinstallStatus::Unsupported { reason },
            libc,
            ..
        }) = preinstall_check.as_ref()
        {
            send_unsupported_telemetry(self.remote_platform.as_ref(), reason, Some(libc), ctx);
            self.flush_stashed_bootstrap(session_info, ctx);
            return;
        }

        let host = ssh_extension_host_key(&session_info.user, &session_info.hostname);
        let (host_choice, prefer_official) = {
            let ssh_settings = SshSettings::as_ref(ctx);
            (
                ssh_settings.extension_choice_for_host(&host),
                *ssh_settings.prefer_official_extension.value(),
            )
        };
        match result {
            Ok(true) => {
                let socket_path = transport.socket_path().clone();
                let warp_owns_control_master = transport.warp_owns_control_master();
                self.state = SshInitState::AwaitingConnect {
                    session_id,
                    session_info,
                    setup_start,
                };
                self.connect_session_for_current_identity(
                    session_id,
                    socket_path,
                    warp_owns_control_master,
                    ctx,
                );
            }
            // ZapNG's own extension is missing. What was remembered for this host comes first,
            // then the preference for Warp's official extension where the host has it.
            Ok(false)
                if transport.official_server_available()
                    && match host_choice {
                        Some(choice) => choice == SshExtensionChoice::Warp,
                        None => prefer_official,
                    } =>
            {
                self.connect_with_official_server(
                    session_id,
                    session_info,
                    transport,
                    setup_start,
                    ctx,
                );
            }
            Ok(false) if host_choice == Some(SshExtensionChoice::None) => {
                self.flush_stashed_bootstrap(session_info, ctx);
            }
            // The host has the SSH extension of the original Zap, which ZapNG's is not
            // installed beside: whether to remove it is always asked, also where ZapNG's
            // would otherwise be installed or updated without asking. Only a user who never
            // installs is left alone.
            Ok(false) if transport.legacy_zap_server_found() => {
                let never_install = host_choice.is_none()
                    && !has_old_binary
                    && *WarpifySettings::as_ref(ctx)
                        .ssh_extension_install_mode
                        .value()
                        == SshExtensionInstallMode::NeverInstall;
                if never_install {
                    self.flush_stashed_bootstrap(session_info, ctx);
                    return;
                }
                let official_available = transport.official_server_available();
                self.state = SshInitState::AwaitingUserChoice {
                    session_info,
                    transport,
                    setup_start,
                };
                self.model_event_dispatcher.update(ctx, |d, ctx| {
                    d.request_remote_server_block(
                        session_id,
                        host,
                        official_available,
                        /* legacy_zap_installed */ true,
                        ctx,
                    );
                });
            }
            Ok(false) if has_old_binary => {
                // Auto-update: a prior install exists, so skip the modal
                // and reinstall.
                self.did_install = true;
                self.state = SshInitState::AwaitingInstall {
                    session_id,
                    session_info,
                    transport: transport.clone(),
                    setup_start,
                    for_update: true,
                };
                RemoteServerManager::handle(ctx).update(ctx, |mgr, ctx| {
                    mgr.install_binary(session_id, transport, true, ctx);
                });
            }
            Ok(false) => {
                let install_mode = match host_choice {
                    // Remembered for this host. The official extension, were it remembered
                    // and still there, was settled on above: without it the host is asked
                    // about again.
                    Some(SshExtensionChoice::ZapNg) => SshExtensionInstallMode::AlwaysInstall,
                    Some(SshExtensionChoice::Warp) => SshExtensionInstallMode::AlwaysAsk,
                    Some(SshExtensionChoice::None) | None => *WarpifySettings::as_ref(ctx)
                        .ssh_extension_install_mode
                        .value(),
                };
                match install_mode {
                    SshExtensionInstallMode::AlwaysAsk => {
                        let official_available = transport.official_server_available();
                        self.state = SshInitState::AwaitingUserChoice {
                            session_info,
                            transport,
                            setup_start,
                        };
                        self.model_event_dispatcher.update(ctx, |d, ctx| {
                            d.request_remote_server_block(
                                session_id,
                                host,
                                official_available,
                                /* legacy_zap_installed */ false,
                                ctx,
                            );
                        });
                    }
                    SshExtensionInstallMode::AlwaysInstall => {
                        self.did_install = true;
                        self.state = SshInitState::AwaitingInstall {
                            session_id,
                            session_info,
                            transport: transport.clone(),
                            setup_start,
                            for_update: false,
                        };
                        RemoteServerManager::handle(ctx).update(ctx, |mgr, ctx| {
                            mgr.install_binary(session_id, transport, false, ctx);
                        });
                    }
                    SshExtensionInstallMode::NeverInstall => {
                        self.flush_stashed_bootstrap(session_info, ctx);
                    }
                }
            }
            Err(err) => {
                log::warn!("Remote server binary check failed: session={session_id:?} error={err}");
                self.flush_stashed_bootstrap(session_info, ctx);
            }
        }
    }

    pub fn handle_ssh_remote_server_install(
        &mut self,
        session_id: SessionId,
        ctx: &mut ModelContext<Self>,
    ) {
        let SshInitState::AwaitingUserChoice { .. } = self.state else {
            log::warn!(
                "Remote server install requested in unexpected state: session={session_id:?}"
            );
            return;
        };

        let SshInitState::AwaitingUserChoice {
            session_info,
            transport,
            setup_start,
        } = std::mem::replace(&mut self.state, SshInitState::Idle)
        else {
            unreachable!("just matched AwaitingUserChoice above");
        };

        // The block that asked was the one about the original Zap's extension: the user
        // agreed to its removal with this install.
        if transport.legacy_zap_server_found() {
            transport.remove_legacy_zap_server_on_install();
        }

        // Reaching this path implies the user explicitly confirmed a
        // fresh install from the modal. Auto-update flows (with an old
        // binary detected) skip the modal entirely and go through
        // `on_binary_check_complete` with `is_update: true`.
        self.did_install = true;
        self.state = SshInitState::AwaitingInstall {
            session_id,
            session_info,
            transport: transport.clone(),
            setup_start,
            for_update: false,
        };
        RemoteServerManager::handle(ctx).update(ctx, |mgr, ctx| {
            mgr.install_binary(session_id, transport, false, ctx);
        });
    }

    /// Called when the remote server session is connected. Flushes the
    /// stashed bootstrap (so the session initializes with a live client)
    /// and emits the `RemoteServerSetupDuration` telemetry event.
    fn on_session_connected(&mut self, session_id: SessionId, ctx: &mut ModelContext<Self>) {
        let SshInitState::AwaitingConnect {
            session_id: expected,
            ..
        } = &self.state
        else {
            return;
        };
        if *expected != session_id {
            return;
        }

        let SshInitState::AwaitingConnect {
            session_info,
            setup_start,
            ..
        } = std::mem::replace(&mut self.state, SshInitState::Idle)
        else {
            unreachable!("just matched AwaitingConnect above");
        };

        if let IsSSHWrapperSession::Yes { socket_path, .. } = &session_info.is_ssh_wrapper_session {
            let connected = (socket_path.clone(), self.server_choice.clone());
            self.connected_ssh.insert(session_id, connected);
        }

        // Flush the stashed bootstrap now that the server is connected.
        // `client_for_session` will return `Some` when the session
        // subsequently initializes, so it picks `RemoteServerCommandExecutor`.
        self.flush_stashed_bootstrap(session_info, ctx);

        let duration_ms = Instant::now()
            .duration_since(setup_start)
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let (remote_os, remote_arch) = self
            .remote_platform
            .as_ref()
            .map(|p| {
                (
                    Some(p.os.as_str().to_owned()),
                    Some(p.arch.as_str().to_owned()),
                )
            })
            .unwrap_or((None, None));
        let remote_libc = self
            .preinstall_check
            .as_ref()
            .map(|check| describe_libc(&check.libc));
        send_telemetry_from_ctx!(
            TelemetryEvent::RemoteServerSetupDuration {
                duration_ms,
                installed_binary: self.did_install,
                remote_os,
                remote_arch,
                remote_libc,
            },
            ctx
        );
    }

    /// Called when the remote server connection failed. Flushes the stashed
    /// bootstrap so the SSH session is not permanently blocked.
    fn on_session_connection_failed(
        &mut self,
        session_id: SessionId,
        ctx: &mut ModelContext<Self>,
    ) {
        let SshInitState::AwaitingConnect {
            session_id: expected,
            ..
        } = &self.state
        else {
            return;
        };
        if *expected != session_id {
            return;
        }

        let SshInitState::AwaitingConnect { session_info, .. } =
            std::mem::replace(&mut self.state, SshInitState::Idle)
        else {
            unreachable!("just matched AwaitingConnect above");
        };
        log::warn!("Remote server connection failed: session={session_id:?}");
        self.flush_stashed_bootstrap(session_info, ctx);
    }

    pub fn handle_ssh_remote_server_skip(
        &mut self,
        session_id: SessionId,
        ctx: &mut ModelContext<Self>,
    ) {
        let SshInitState::AwaitingUserChoice { session_info, .. } =
            std::mem::replace(&mut self.state, SshInitState::Idle)
        else {
            log::warn!("Remote server skip requested in unexpected state: session={session_id:?}");
            return;
        };
        self.flush_stashed_bootstrap(session_info, ctx);
    }

    fn on_binary_install_complete(
        &mut self,
        session_id: SessionId,
        result: Result<(), Arc<Error>>,
        ctx: &mut ModelContext<Self>,
    ) {
        let expected = match &self.state {
            SshInitState::AwaitingInstall { session_id, .. } => *session_id,
            _ => return,
        };
        if expected != session_id {
            return;
        }

        let (session_info, transport, setup_start) =
            match std::mem::replace(&mut self.state, SshInitState::Idle) {
                SshInitState::AwaitingInstall {
                    session_info,
                    transport,
                    setup_start,
                    ..
                } => (session_info, transport, setup_start),
                _ => unreachable!("just matched AwaitingInstall above"),
            };
        match result {
            Ok(()) => {
                let socket_path = transport.socket_path().clone();
                let warp_owns_control_master = transport.warp_owns_control_master();
                self.state = SshInitState::AwaitingConnect {
                    session_id,
                    session_info,
                    setup_start,
                };
                self.connect_session_for_current_identity(
                    session_id,
                    socket_path,
                    warp_owns_control_master,
                    ctx,
                );
            }
            Err(err) => {
                log::warn!(
                    "Remote server binary install failed: session={session_id:?} error={err}"
                );
                self.flush_stashed_bootstrap(session_info, ctx);
            }
        }
    }

    /// Builds a fresh [`RemoteServerAuthContext`] that captures the current
    /// crash-reporting preference from [`PrivacySettings`], so each
    /// connection attempt uses the latest value without requiring a
    /// long-lived cache or subscription.
    fn build_auth_context(&self, ctx: &ModelContext<Self>) -> Arc<RemoteServerAuthContext> {
        let auth_state = AuthStateProvider::as_ref(ctx).get().clone();
        let crash_reporting_enabled = PrivacySettings::handle(ctx)
            .as_ref(ctx)
            .is_crash_reporting_enabled;
        Arc::new(server_api_auth_context(auth_state, crash_reporting_enabled))
    }

    /// A transport for the current SSH connection, which starts the server the connection's
    /// other transports settled on.
    fn new_transport(
        &self,
        socket_path: PathBuf,
        auth_context: Arc<RemoteServerAuthContext>,
        warp_owns_control_master: bool,
    ) -> SshTransport {
        SshTransport::new(socket_path, auth_context, warp_owns_control_master)
            .sharing_server_choice(self.server_choice.clone())
    }

    /// Serves the session with Warp's official SSH extension, which the host has: the
    /// transport settles on it and connects.
    fn connect_with_official_server(
        &mut self,
        session_id: SessionId,
        session_info: SessionInfo,
        transport: SshTransport,
        setup_start: Instant,
        ctx: &mut ModelContext<Self>,
    ) {
        if !transport.use_official_server() {
            self.flush_stashed_bootstrap(session_info, ctx);
            return;
        }
        let socket_path = transport.socket_path().clone();
        let warp_owns_control_master = transport.warp_owns_control_master();
        self.state = SshInitState::AwaitingConnect {
            session_id,
            session_info,
            setup_start,
        };
        self.connect_session_for_current_identity(
            session_id,
            socket_path,
            warp_owns_control_master,
            ctx,
        );
    }

    /// Called when the user chose, in the block that asks about a missing extension, to use
    /// Warp's official one.
    pub fn handle_ssh_remote_server_use_official(
        &mut self,
        session_id: SessionId,
        ctx: &mut ModelContext<Self>,
    ) {
        let SshInitState::AwaitingUserChoice {
            session_info,
            transport,
            setup_start,
        } = std::mem::replace(&mut self.state, SshInitState::Idle)
        else {
            log::warn!(
                "Official remote server requested in unexpected state: session={session_id:?}"
            );
            return;
        };
        self.connect_with_official_server(session_id, session_info, transport, setup_start, ctx);
    }

    fn connect_session_for_current_identity(
        &mut self,
        session_id: SessionId,
        socket_path: PathBuf,
        warp_owns_control_master: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let auth_context = self.build_auth_context(ctx);
        let transport =
            self.new_transport(socket_path, auth_context.clone(), warp_owns_control_master);
        RemoteServerManager::handle(ctx).update(ctx, |mgr, ctx| {
            mgr.connect_session(session_id, transport, auth_context, ctx);
        });
    }
}

fn connection_label_for_session_info(session_info: &SessionInfo) -> String {
    let ssh_host = session_info
        .subshell_info
        .as_ref()
        .and_then(|info| info.ssh_connection_info.as_ref())
        .and_then(|ssh| ssh.host.as_deref());

    connection_label_from_session_hosts(&session_info.user, &session_info.hostname, ssh_host)
}

fn connection_label_from_session_hosts(
    user: &str,
    hostname: &str,
    ssh_host: Option<&str>,
) -> String {
    let host = ssh_host
        .filter(|host| !host.is_empty())
        .map(connection_label_from_ssh_host)
        .or_else(|| (!hostname.is_empty()).then(|| hostname.to_string()));

    connection_label_from_user_and_host(user, host.as_deref())
}

fn connection_label_from_user_and_host(user: &str, host: Option<&str>) -> String {
    match (user.is_empty(), host.filter(|host| !host.is_empty())) {
        (false, Some(host)) => format!("{user}@{host}"),
        (false, None) => user.to_string(),
        (true, Some(host)) => host.to_string(),
        (true, None) => crate::t!("util-path-remote-host"),
    }
}

fn connection_label_from_ssh_host(host: &str) -> String {
    host.rsplit_once('@')
        .map_or(host, |(_user, host)| host)
        .to_string()
}
/// Describes a [`RemoteLibc`] as a short string for telemetry.
fn describe_libc(libc: &RemoteLibc) -> String {
    match libc {
        RemoteLibc::Glibc(version) => format!("glibc {version}"),
        RemoteLibc::NonGlibc { name } => name.clone(),
        RemoteLibc::Unknown => "unknown".to_string(),
    }
}

fn send_unsupported_telemetry<T: EventLoopSender>(
    remote_platform: Option<&RemotePlatform>,
    unsupported_reason: &UnsupportedReason,
    detected_libc: Option<&RemoteLibc>,
    ctx: &mut ModelContext<RemoteServerController<T>>,
) {
    let (remote_os, remote_arch) = remote_platform
        .map(|p| {
            (
                Some(p.os.as_str().to_owned()),
                Some(p.arch.as_str().to_owned()),
            )
        })
        .unwrap_or((None, None));
    let detected_libc = detected_libc
        .map(describe_libc)
        .unwrap_or_else(|| "unknown".to_string());
    send_telemetry_from_ctx!(
        TelemetryEvent::RemoteServerHostUnsupported {
            remote_os,
            remote_arch,
            unsupported_reason: unsupported_reason.clone(),
            detected_libc,
        },
        ctx
    );
}

#[cfg(test)]
#[path = "remote_server_controller_tests.rs"]
mod tests;
