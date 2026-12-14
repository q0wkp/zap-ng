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
#[cfg(unix)]
use crate::remote_server::other_user;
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
    /// The SSH wrapper session the extension serves in this pane, with the ControlMaster
    /// socket of its connection.
    connected_ssh: Option<(SessionId, PathBuf)>,
    /// The subshells of other users of the host (`sudo -s`, `su`) that are served through a
    /// relay, each with the command that starts its user's proxy from its shell.
    relayed_sessions: HashMap<SessionId, String>,
    /// The subshells of other users whose choice block is showing.
    subshells_awaiting_choice: HashMap<SessionId, OtherUserSubshell>,
}

/// A subshell under another user of the host than the SSH session's.
#[derive(Clone)]
struct OtherUserSubshell {
    /// The ControlMaster socket of the SSH connection it runs in.
    control_socket: PathBuf,
    user: String,
    hostname: String,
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
            }
            RemoteServerManagerEvent::SessionConnectionFailed { session_id, .. } => {
                me.relayed_sessions.remove(session_id);
                me.on_session_connection_failed(*session_id, ctx);
            }
            RemoteServerManagerEvent::SessionDeregistered { session_id } => {
                me.relayed_sessions.remove(session_id);
                me.subshells_awaiting_choice.remove(session_id);
                if me
                    .connected_ssh
                    .as_ref()
                    .is_some_and(|(connected, _)| connected == session_id)
                {
                    me.connected_ssh = None;
                }
            }
            RemoteServerManagerEvent::SessionConnecting { .. }
            | RemoteServerManagerEvent::SessionDisconnected { .. }
            | RemoteServerManagerEvent::SessionReconnected { .. }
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
            connected_ssh: None,
            relayed_sessions: HashMap::new(),
            subshells_awaiting_choice: HashMap::new(),
        }
    }

    /// A subshell was initialized. One under the user of a session around it already
    /// shares that session's connection (`ModelEventDispatcher`). One under another user of
    /// the same host (`su`, `sudo -s`) is to that user what a new SSH connection is: the
    /// user has an install of the extension of its own, which is looked for, asked about
    /// and installed as for a new host, and a server that runs as that user.
    #[cfg(unix)]
    fn on_subshell_bootstrapped(&mut self, session_id: SessionId, ctx: &mut ModelContext<Self>) {
        if !FeatureFlag::SshRemoteServer.is_enabled() {
            return;
        }
        let Some((ssh_session_id, control_socket)) = self.connected_ssh.clone() else {
            return;
        };
        let sessions = self.model_event_dispatcher.as_ref(ctx).sessions().clone();
        let subshell = sessions.read(ctx, |sessions, ctx| {
            let manager = RemoteServerManager::as_ref(ctx);
            let session = sessions.get(session_id)?;
            session.subshell_info().as_ref()?;
            // Not one that shares a connection, and only inside the session served here.
            if manager.session(session_id).is_some()
                || manager.client_for_session(ssh_session_id).is_none()
            {
                return None;
            }
            let ssh_session = sessions.ssh_wrapper_session_of(session_id)?;
            if ssh_session.id() != ssh_session_id || ssh_session.user() == session.user() {
                return None;
            }
            Some(OtherUserSubshell {
                control_socket,
                user: session.user().to_owned(),
                hostname: session.hostname().to_owned(),
            })
        });
        let Some(subshell) = subshell else {
            return;
        };
        // The install the user gets is a copy of the login user's, of ZapNG's own server.
        let auth_context = self.build_auth_context(ctx);
        if !self
            .new_transport(subshell.control_socket.clone(), auth_context, false)
            .serves_other_users()
        {
            return;
        }
        self.run_in_subshell(
            session_id,
            other_user::check_script(),
            move |me, output, ctx| {
                let install = output.as_deref().and_then(other_user::parse_check);
                me.on_subshell_install_checked(session_id, subshell, install, ctx);
            },
            ctx,
        );
    }

    #[cfg(not(unix))]
    fn on_subshell_bootstrapped(&mut self, _: SessionId, _: &mut ModelContext<Self>) {}

    /// Runs `command` in the shell of `session_id`, typed into it as a completion's
    /// commands are, and hands its output to `then`; `None` when it could not be run.
    #[cfg(unix)]
    fn run_in_subshell(
        &mut self,
        session_id: SessionId,
        command: String,
        then: impl FnOnce(&mut Self, Option<String>, &mut ModelContext<Self>) + 'static,
        ctx: &mut ModelContext<Self>,
    ) {
        let sessions = self.model_event_dispatcher.as_ref(ctx).sessions().clone();
        let Some((executor, shell)) = sessions.read(ctx, |sessions, _| {
            Some((
                sessions.in_band_executor(session_id)?,
                sessions.get(session_id)?.shell().clone(),
            ))
        }) else {
            then(self, None, ctx);
            return;
        };
        ctx.spawn(
            async move { executor.execute_command(&command, &shell, None, None).await },
            move |me, result, ctx| {
                let output = match result {
                    Ok(output) => Some(String::from_utf8_lossy(&output.stdout).into_owned()),
                    Err(error) => {
                        log::warn!("A command in subshell {session_id:?} failed: {error:#}");
                        None
                    }
                };
                then(me, output, ctx);
            },
        );
    }

    /// What the other user has installed is known: connects, installs or asks, as
    /// `on_binary_check_complete` does for a new SSH connection.
    #[cfg(unix)]
    fn on_subshell_install_checked(
        &mut self,
        session_id: SessionId,
        subshell: OtherUserSubshell,
        install: Option<other_user::Install>,
        ctx: &mut ModelContext<Self>,
    ) {
        let host = ssh_extension_host_key(&subshell.user, &subshell.hostname);
        let host_choice = SshSettings::as_ref(ctx).extension_choice_for_host(&host);
        match install {
            None => log::warn!("Could not tell what subshell {session_id:?} has installed"),
            Some(other_user::Install::Present) => {
                self.connect_other_user_subshell(session_id, subshell, ctx);
            }
            Some(other_user::Install::Outdated) => {
                self.install_for_other_user(session_id, subshell, ctx);
            }
            Some(other_user::Install::Missing) => {
                let install_mode = match host_choice {
                    Some(SshExtensionChoice::Zapify) => SshExtensionInstallMode::AlwaysInstall,
                    Some(SshExtensionChoice::None) => SshExtensionInstallMode::NeverInstall,
                    Some(SshExtensionChoice::Warpify) | None => *WarpifySettings::as_ref(ctx)
                        .ssh_extension_install_mode
                        .value(),
                };
                match install_mode {
                    SshExtensionInstallMode::AlwaysInstall => {
                        self.install_for_other_user(session_id, subshell, ctx);
                    }
                    SshExtensionInstallMode::NeverInstall => {}
                    SshExtensionInstallMode::AlwaysAsk => {
                        self.subshells_awaiting_choice.insert(session_id, subshell);
                        self.model_event_dispatcher.update(ctx, |d, ctx| {
                            d.request_remote_server_block(
                                session_id, host, /* official_available */ false,
                                /* legacy_zap_installed */ false, ctx,
                            );
                        });
                    }
                }
            }
        }
    }

    /// Installs the extension for the other user: the login user stages a copy of its own
    /// install, and the subshell copies it into its user's home directory.
    #[cfg(unix)]
    fn install_for_other_user(
        &mut self,
        session_id: SessionId,
        subshell: OtherUserSubshell,
        ctx: &mut ModelContext<Self>,
    ) {
        let stage_dir = other_user::new_stage_dir();
        let control_socket = subshell.control_socket.clone();
        let staged_dir = stage_dir.clone();
        ctx.spawn(
            async move { other_user::stage(&control_socket, &staged_dir).await },
            move |me, staged, ctx| {
                let sum = match staged {
                    Ok(sum) => sum,
                    Err(error) => {
                        log::warn!("The extension for subshell {session_id:?}: {error:#}");
                        me.unstage_for_other_user(&subshell, stage_dir, ctx);
                        return;
                    }
                };
                me.run_in_subshell(
                    session_id,
                    other_user::install_script(&stage_dir, &sum),
                    move |me, output, ctx| {
                        me.unstage_for_other_user(&subshell, stage_dir, ctx);
                        if output.as_deref().is_some_and(other_user::installed) {
                            log::info!("Installed the extension for subshell {session_id:?}");
                            me.connect_other_user_subshell(session_id, subshell, ctx);
                        } else {
                            log::warn!(
                                "The extension could not be installed for subshell \
                                 {session_id:?}: {output:?}"
                            );
                        }
                    },
                    ctx,
                );
            },
        );
    }

    #[cfg(unix)]
    fn unstage_for_other_user(
        &mut self,
        subshell: &OtherUserSubshell,
        stage_dir: String,
        ctx: &mut ModelContext<Self>,
    ) {
        let control_socket = subshell.control_socket.clone();
        ctx.spawn(
            async move { other_user::unstage(&control_socket, &stage_dir).await },
            |_, (), _| {},
        );
    }

    /// Gives the subshell a connection of its own to its user's server: the user's proxy is
    /// started from the subshell itself and reached through a relay on the SSH connection.
    #[cfg(unix)]
    fn connect_other_user_subshell(
        &mut self,
        session_id: SessionId,
        subshell: OtherUserSubshell,
        ctx: &mut ModelContext<Self>,
    ) {
        let sessions = self.model_event_dispatcher.as_ref(ctx).sessions().clone();
        let Some((shell_type, shell_path)) = sessions.read(ctx, |sessions, _| {
            let session = sessions.get(session_id)?;
            Some((
                session.shell().shell_type().name().to_owned(),
                session.shell().shell_path().clone(),
            ))
        }) else {
            return;
        };
        let socket = format!("/tmp/zap-ng-relay-{}/s", uuid::Uuid::new_v4().simple());
        let auth_context = self.build_auth_context(ctx);
        // The connection is the SSH session's: this transport never closes its master.
        let transport = self.new_transport(subshell.control_socket, auth_context.clone(), false);
        log::info!("Serving subshell {session_id:?} of another user through a relay");
        self.relayed_sessions
            .insert(session_id, transport.relayed_proxy_command(&socket));

        let (started_tx, started_rx) = async_channel::unbounded();
        ctx.spawn_stream_local(
            started_rx,
            move |me, (), ctx| me.start_relayed_proxy(session_id, ctx),
            |_, _| {},
        );
        let transport = transport.through_relay(RelayEnd {
            socket,
            peer_user: subshell.user,
            started: started_tx,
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
                        Some(choice) => choice == SshExtensionChoice::Warpify,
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
                    Some(SshExtensionChoice::Zapify) => SshExtensionInstallMode::AlwaysInstall,
                    Some(SshExtensionChoice::Warpify) => SshExtensionInstallMode::AlwaysAsk,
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
        #[cfg(unix)]
        if let Some(subshell) = self.subshells_awaiting_choice.remove(&session_id) {
            self.install_for_other_user(session_id, subshell, ctx);
            return;
        }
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
            self.connected_ssh = Some((session_id, socket_path.clone()));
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
        if self.subshells_awaiting_choice.remove(&session_id).is_some() {
            return;
        }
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
