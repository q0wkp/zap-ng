// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

//! MCP startup helpers shared by the agent driver's setup path.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cloud_object_models::{JSONMCPServer, MCPServerState};
use futures::channel::oneshot;
use futures::future::{self, Either};
use oneshot::Canceled;
use uuid::Uuid;
use warp_cli::mcp::MCPSpec;
use warp_managed_secrets::ManagedSecretValue;
use warpui::r#async::{FutureExt as _, TimeoutError};
use warpui::{ModelContext, ModelSpawner, SingletonEntity};

use super::{AgentDriver, AgentDriverError};
use crate::ai::blocklist::BlocklistAIPermissions;
use crate::ai::mcp::parsing::{ParsedTemplatableMCPServerResult, normalize_mcp_json, resolve_json};
use crate::ai::mcp::templatable_manager::TemplatableMCPServerManagerEvent;
use crate::ai::mcp::{
    FileBasedMCPManager, FileBasedMCPManagerEvent, TemplatableMCPServerInstallation,
    TemplatableMCPServerManager,
};

/// Default readiness timeout when driver options do not supply an override.
pub(crate) const MCP_SERVER_STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

/// Warn that an MCP server's `{{secret_name}}` references resolved to nothing.
/// Logs secret names only; resolved values must never reach a log line.
fn log_unresolved_secret_refs(
    installation: &TemplatableMCPServerInstallation,
    unresolved_secret_names: &[String],
) {
    if unresolved_secret_names.is_empty() {
        return;
    }
    log::warn!(
        "MCP server '{}' references secret(s) that are not available to this run: {}. \
     Check that each secret exists and is attached to this agent or run.",
        installation.templatable_mcp_server().name,
        unresolved_secret_names.join(", ")
    );
}

fn get_mcp_servers_to_start(
    uuids: &[uuid::Uuid],
    ctx: &mut ModelContext<AgentDriver>,
) -> Result<HashSet<Uuid>, AgentDriverError> {
    let templatable_mcp_manager = TemplatableMCPServerManager::handle(ctx);

    let mut servers_to_start: HashSet<Uuid> = HashSet::new();

    for uuid in uuids.iter() {
        if templatable_mcp_manager
            .as_ref(ctx)
            .is_server_active_or_pending(*uuid)
        {
            log::debug!("MCP server {uuid} is already active or pending; skipping");
            continue;
        } else if templatable_mcp_manager
            .as_ref(ctx)
            .get_installed_server(uuid)
            .is_some()
        {
            servers_to_start.insert(*uuid);
        } else {
            return Err(AgentDriverError::MCPServerNotFound(*uuid));
        }
    }

    Ok(servers_to_start)
}

/// Subscribe to MCP server state changes and wait for every server in
/// `servers` (keyed by installation UUID, valued by display name) to reach
/// a terminal state (`Running` or `FailedToStart`), up to the configured
/// startup timeout.
///
/// Returns [`AgentDriverError::MCPStartupFailed`] naming the servers that
/// failed to start or were still starting at the deadline. Callers decide
/// whether that is fatal (see strict MCP startup handling in
/// `run_internal`).
///
/// Must be called before the servers are spawned so no state changes are
/// missed, and never concurrently with another MCP wait: the driver keeps
/// at most one subscription to [`TemplatableMCPServerManager`].
fn wait_for_mcp_servers_started(
    me: &AgentDriver,
    servers: HashMap<Uuid, String>,
    ctx: &mut ModelContext<AgentDriver>,
) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
    // If no servers to wait for, complete immediately.
    if servers.is_empty() {
        return Either::Right(future::ready(Ok(())));
    }

    // Stall for user-configured timeout, else 20 seconds (configured in [`AgentDriverOptions`]).
    let timeout = me.mcp_startup_timeout;
    let (tx, rx) = oneshot::channel::<()>();
    let mut tx = Some(tx);

    let pending = Arc::new(Mutex::new(servers));
    let failed: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let pending_for_subscription = Arc::clone(&pending);
    let failed_for_subscription = Arc::clone(&failed);

    let templatable_mcp_manager = TemplatableMCPServerManager::handle(ctx);

    // Clear any stale subscription left behind by a previous wait that
    // timed out, so it can't tear down this wait's subscription.
    ctx.unsubscribe_from_model(&templatable_mcp_manager);
    ctx.subscribe_to_model(&templatable_mcp_manager, move |_me, manager, event, ctx| {
        let TemplatableMCPServerManagerEvent::StateChanged { uuid, state } = event else {
            return;
        };
        let Ok(mut pending_servers) = pending_for_subscription.lock() else {
            return;
        };
        let Some(name) = pending_servers.get(uuid).cloned() else {
            // If we receive a state change for a server that we're not waiting for, ignore it.
            return;
        };
        match state {
            MCPServerState::Running => {
                pending_servers.remove(uuid);
            }
            MCPServerState::FailedToStart => {
                pending_servers.remove(uuid);
                let error = TemplatableMCPServerManager::as_ref(ctx)
                    .get_server_error_message(*uuid)
                    .map(|message| format!(": {message}"))
                    .unwrap_or_default();
                let detail = format!("'{name}' failed to start{error}");
                log::warn!("MCP server {detail}");
                if let Ok(mut failed_servers) = failed_for_subscription.lock() {
                    failed_servers.push(detail);
                }
            }
            MCPServerState::NotRunning
            | MCPServerState::Starting
            | MCPServerState::Authenticating
            | MCPServerState::ShuttingDown => return,
        }
        if pending_servers.is_empty() {
            log::info!("All requested MCP servers reached a terminal state");
            if let Some(sender) = tx.take() {
                let _ = sender.send(());
            }
            ctx.unsubscribe_from_model(&manager);
        }
    });

    let spawner = ctx.spawner();
    Either::Left(async move {
        let wait_result = rx.with_timeout(timeout).await;

        let mut still_starting: Vec<String> = Vec::new();
        match wait_result {
            Ok(Ok(())) => {}
            Ok(Err(Canceled)) => {
                log::error!("Subscription dropped before MCP servers started");
                return Err(AgentDriverError::InvalidRuntimeState);
            }
            Err(TimeoutError) => {
                still_starting = pending
                    .lock()
                    .map(|pending_servers| pending_servers.values().cloned().collect())
                    .unwrap_or_default();
                still_starting.sort();
                // The subscription is now stale; remove it so it can't
                // tear down a later wait's subscription. This completes
                // before this future resolves, so it cannot race with a
                // subsequent wait.
                let _ = spawner
                    .spawn(|_, ctx| {
                        let manager = TemplatableMCPServerManager::handle(ctx);
                        ctx.unsubscribe_from_model(&manager);
                    })
                    .await;
            }
        }

        let mut details = failed
            .lock()
            .map(|failed_servers| failed_servers.clone())
            .unwrap_or_default();
        details.sort();
        details.extend(
            still_starting
                .iter()
                .map(|name| format!("'{name}' did not start within {}s", timeout.as_secs())),
        );

        if details.is_empty() {
            Ok(())
        } else {
            Err(AgentDriverError::MCPStartupFailed { details })
        }
    })
}

fn spawn_inactive_servers(servers_to_start: HashSet<Uuid>, ctx: &mut ModelContext<AgentDriver>) {
    let templatable_mcp_manager = TemplatableMCPServerManager::handle(ctx);
    templatable_mcp_manager.update(ctx, |manager, ctx| {
        for uuid in servers_to_start {
            manager.spawn_server(uuid, ctx);
        }
    });
}

pub(super) fn start_mcp_servers(
    me: &AgentDriver,
    uuids: &[uuid::Uuid],
    ctx: &mut ModelContext<AgentDriver>,
) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
    let servers_to_start = match get_mcp_servers_to_start(uuids, ctx) {
        Ok(val) => val,
        Err(e) => {
            return Either::Right(future::ready(Err(e)));
        }
    };

    // If we don't need to start any servers, complete immediately.
    if servers_to_start.is_empty() {
        return Either::Right(future::ready(Ok(())));
    }

    log::info!("Starting {} MCP servers...", servers_to_start.len());

    let named_servers: HashMap<Uuid, String> = {
        let manager = TemplatableMCPServerManager::as_ref(ctx);
        servers_to_start
            .iter()
            .map(|uuid| {
                let name = manager
                    .get_installed_server(uuid)
                    .map(|installation| installation.templatable_mcp_server().name.clone())
                    .unwrap_or_else(|| uuid.to_string());
                (*uuid, name)
            })
            .collect()
    };
    let wait = wait_for_mcp_servers_started(me, named_servers, ctx);

    spawn_inactive_servers(servers_to_start, ctx);

    Either::Left(wait)
}

/// Start ephemeral MCP servers from inline JSON specifications.
/// These servers are not persisted and exist only for the duration of the agent run.
pub(super) fn start_ephemeral_mcp_servers(
    me: &AgentDriver,
    installations: Vec<TemplatableMCPServerInstallation>,
    ctx: &mut ModelContext<AgentDriver>,
) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
    if installations.is_empty() {
        return Either::Right(future::ready(Ok(())));
    }
    let (installations, mut unresolved_failures) =
        AgentDriver::apply_secrets_to_ephemeral_mcp_installations(installations, &me.secrets);

    if !installations.is_empty() {
        log::info!("Starting {} ephemeral MCP servers...", installations.len());
    }

    let named_servers: HashMap<Uuid, String> = installations
        .iter()
        .map(|installation| {
            (
                installation.uuid(),
                installation.templatable_mcp_server().name.clone(),
            )
        })
        .collect();
    let wait = wait_for_mcp_servers_started(me, named_servers, ctx);

    // Spawn the ephemeral servers.
    let templatable_mcp_manager = TemplatableMCPServerManager::handle(ctx);
    templatable_mcp_manager.update(ctx, move |manager, ctx| {
        for installation in installations {
            manager.spawn_cli_ephemeral_server(installation, ctx);
        }
    });

    Either::Left(async move {
        let mut failures = match wait.await {
            Ok(()) => Vec::new(),
            Err(AgentDriverError::MCPStartupFailed { details }) => details,
            Err(other) => return Err(other),
        };
        failures.append(&mut unresolved_failures);
        if failures.is_empty() {
            Ok(())
        } else {
            failures.sort();
            Err(AgentDriverError::MCPStartupFailed { details: failures })
        }
    })
}

pub(super) fn wait_for_file_based_mcps_running(
    uuids: Vec<Uuid>,
    ctx: &mut ModelContext<AgentDriver>,
) -> impl Future<Output = ()> + use<> {
    // Filter out UUIDs that have already reached a terminal state.
    let mut pending_uuids: HashSet<Uuid> = {
        let templatable_manager = TemplatableMCPServerManager::as_ref(ctx);
        uuids
            .into_iter()
            .filter(|uuid| {
                !matches!(
                    templatable_manager.get_server_state(*uuid),
                    Some(MCPServerState::Running) | Some(MCPServerState::FailedToStart)
                )
            })
            .collect()
    };

    if pending_uuids.is_empty() {
        log::info!("All file-based MCP servers are already running; proceeding");
        return Either::Right(future::ready(()));
    }

    let (tx, rx) = oneshot::channel::<()>();
    let mut tx = Some(tx);

    let templatable_manager_handle = TemplatableMCPServerManager::handle(ctx);
    ctx.subscribe_to_model(
        &templatable_manager_handle,
        move |_me, manager, event, ctx| {
            if let TemplatableMCPServerManagerEvent::StateChanged { uuid, state } = event {
                if !pending_uuids.contains(uuid) {
                    return;
                }
                match state {
                    MCPServerState::Running | MCPServerState::FailedToStart => {
                        pending_uuids.remove(uuid);
                    }
                    _ => {
                        return;
                    }
                }
                if pending_uuids.is_empty() {
                    log::info!("All file-based MCP servers reached a terminal state; proceeding");
                    if let Some(sender) = tx.take() {
                        let _ = sender.send(());
                    }
                    ctx.unsubscribe_from_model(&manager);
                }
            }
        },
    );

    Either::Left(async move {
        match rx.with_timeout(MCP_SERVER_STARTUP_TIMEOUT).await {
            Ok(Ok(())) => {}
            Ok(Err(Canceled)) => {
                log::warn!(
                    "File-based MCP server readiness subscription dropped early; proceeding"
                );
            }
            Err(TimeoutError) => {
                log::warn!(
                    "Timed out waiting for file-based MCP servers to reach a terminal state; proceeding without"
                );
            }
        }
    })
}

impl AgentDriver {
    /// Resolve MCP specs into a map of MCP name to `JSONMCPServer` for use in
    /// third-party harnesses. Each spec is fully resolved (secrets applied, templates
    /// rendered) so harnesses can serialize directly into their native config format.
    pub(super) fn resolve_mcp_specs_to_json(
        specs: &[MCPSpec],
        secrets: &HashMap<String, ManagedSecretValue>,
        ctx: &ModelContext<Self>,
    ) -> Result<HashMap<String, JSONMCPServer>, AgentDriverError> {
        let (existing_uuids, mut ephemeral_installations) = Self::resolve_mcp_specs(specs)?;
        let mut result = HashMap::new();

        // Resolve UUID-referenced servers from the TemplatableMCPServerManager.
        let manager = TemplatableMCPServerManager::as_ref(ctx);
        for uuid in &existing_uuids {
            let installation = manager
                .get_installed_server(uuid)
                .ok_or(AgentDriverError::MCPServerNotFound(*uuid))?
                .clone();
            let mut installation = installation;
            let unresolved_secret_names = installation.apply_secrets(secrets);
            if !unresolved_secret_names.is_empty() {
                return Err(AgentDriverError::MCPUnresolvedSecrets {
                    server_name: installation.templatable_mcp_server().name.clone(),
                    secret_names: unresolved_secret_names,
                });
            }
            let resolved = resolve_json(&installation);
            let servers: HashMap<String, JSONMCPServer> = serde_json::from_str(&resolved)
                .map_err(|e| AgentDriverError::MCPJsonParseError(e.to_string()))?;
            result.extend(servers);
        }

        // Resolve ephemeral (inline JSON) servers.
        for installation in ephemeral_installations.iter_mut() {
            let unresolved_secret_names = installation.apply_secrets(secrets);
            if !unresolved_secret_names.is_empty() {
                return Err(AgentDriverError::MCPUnresolvedSecrets {
                    server_name: installation.templatable_mcp_server().name.clone(),
                    secret_names: unresolved_secret_names,
                });
            }
            let resolved = resolve_json(installation);
            let servers: HashMap<String, JSONMCPServer> = serde_json::from_str(&resolved)
                .map_err(|e| AgentDriverError::MCPJsonParseError(e.to_string()))?;
            result.extend(servers);
        }

        Ok(result)
    }

    fn apply_secrets_to_ephemeral_mcp_installations(
        installations: Vec<TemplatableMCPServerInstallation>,
        secrets: &HashMap<String, ManagedSecretValue>,
    ) -> (Vec<TemplatableMCPServerInstallation>, Vec<String>) {
        let mut ready = Vec::with_capacity(installations.len());
        let mut failures = Vec::new();

        for mut installation in installations {
            let unresolved_secret_names = installation.apply_secrets(secrets);
            if unresolved_secret_names.is_empty() {
                ready.push(installation);
                continue;
            }

            log_unresolved_secret_refs(&installation, &unresolved_secret_names);
            failures.push(format!(
                "'{}' was not started: unresolved secret reference(s): {}",
                installation.templatable_mcp_server().name,
                unresolved_secret_names.join(", ")
            ));
        }

        (ready, failures)
    }

    /// Resolve MCP specs into UUIDs for existing servers and ephemeral installations for inline specs.
    ///
    /// Returns (existing_server_uuids, ephemeral_installations)
    pub(super) fn resolve_mcp_specs(
        specs: &[MCPSpec],
    ) -> Result<(Vec<Uuid>, Vec<TemplatableMCPServerInstallation>), AgentDriverError> {
        let mut existing_uuids = Vec::new();
        let mut ephemeral_installations = Vec::new();

        for spec in specs {
            match spec {
                MCPSpec::Uuid(uuid) => {
                    existing_uuids.push(*uuid);
                }
                MCPSpec::Json(json_str) => {
                    // Normalize the JSON - if it's a single server definition (has command or url
                    // at top level), wrap it with a generated name.
                    let normalized_json = normalize_mcp_json(json_str)
                        .map_err(|e| AgentDriverError::MCPJsonParseError(e.to_string()))?;

                    // Parse as inline MCP server configuration
                    let parsed_results =
                        ParsedTemplatableMCPServerResult::from_user_json(&normalized_json)
                            .map_err(|e| AgentDriverError::MCPJsonParseError(e.to_string()))?;

                    for result in parsed_results {
                        let installation = result
                            .templatable_mcp_server_installation
                            .ok_or(AgentDriverError::MCPMissingVariables)?;
                        ephemeral_installations.push(installation);
                    }
                }
            }
        }

        Ok((existing_uuids, ephemeral_installations))
    }

    /// Start MCP servers from profile allowlist for the terminal.
    pub(super) fn start_profile_mcp_servers(
        &self,
        ctx: &mut ModelContext<Self>,
    ) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
        let terminal_id = self.terminal_driver.as_ref(ctx).terminal_view().id();
        let permissions = BlocklistAIPermissions::as_ref(ctx);
        let profile_allowlist = permissions.get_mcp_allowlist(ctx, Some(terminal_id));

        if !profile_allowlist.is_empty() {
            log::info!(
                "Starting {} MCP servers allowlisted in profile",
                profile_allowlist.len()
            );
        }
        start_mcp_servers(self, &profile_allowlist, ctx)
    }

    /// Fold an MCP startup result into `degraded`, propagating any error that
    /// is fatal regardless of the strict MCP startup setting.
    pub(super) fn collect_mcp_degradation(
        result: Result<(), AgentDriverError>,
        degraded: &mut Vec<String>,
    ) -> Result<(), AgentDriverError> {
        match result {
            Ok(()) => Ok(()),
            Err(AgentDriverError::MCPStartupFailed { details }) => {
                degraded.extend(details);
                Ok(())
            }
            Err(other) => Err(other),
        }
    }

    /// Apply strict MCP startup handling to a startup result.
    ///
    /// Degraded startup (`MCPStartupFailed`) is fatal only in strict mode.
    /// Otherwise the run continues without the unavailable servers and the
    /// degradation is logged.
    pub(super) async fn handle_mcp_startup_result(
        result: Result<(), AgentDriverError>,
        foreground: &ModelSpawner<Self>,
    ) -> Result<(), AgentDriverError> {
        let Err(error) = result else {
            return Ok(());
        };
        let AgentDriverError::MCPStartupFailed { details } = &error else {
            return Err(error);
        };
        let details = details.join("; ");

        let strict = foreground.spawn(|me, _| me.strict_mcp_startup).await?;
        if strict {
            return Err(error);
        }

        log::warn!(
            "MCP startup degraded ({details}); continuing without the unavailable MCP servers"
        );

        Ok(())
    }

    /// Wait for all file-based MCP servers with the given UUIDs to reach a terminal state
    /// (`Running` or `FailedToStart`). Non-fatal: always completes without returning an error.
    ///
    /// **Sequencing note:** `AgentDriver` supports only one active subscription to
    /// [`TemplatableMCPServerManager`] at a time. This function, [`Self::start_mcp_servers`],
    /// and [`Self::start_ephemeral_mcp_servers`] must therefore run sequentially, never
    /// concurrently.
    /// Await the one-time initial global home-config MCP scan (e.g. `~/.warp/.mcp.json`,
    /// `~/.claude.json`, `~/.codex/config.toml`), returning the UUIDs of servers that were
    /// actually auto-start requested while it ran.
    ///
    /// Checks [`FileBasedMCPManager::initial_global_scan_result`] before subscribing for the
    /// transient completion event. Non-fatal: resolves with an empty snapshot on timeout or
    /// cancellation.
    pub(super) fn wait_for_initial_global_file_based_mcp_scan(
        &self,
        timeout: Duration,
        ctx: &mut ModelContext<Self>,
    ) -> impl Future<Output = Vec<Uuid>> + use<> {
        let manager = FileBasedMCPManager::handle(ctx);
        if let Some(wait_uuids) = manager.as_ref(ctx).initial_global_scan_result() {
            return Either::Right(future::ready(wait_uuids));
        }

        log::info!("Waiting for the initial global file-based MCP scan to complete...");
        let (tx, rx) = oneshot::channel::<Vec<Uuid>>();
        let mut tx = Some(tx);
        ctx.subscribe_to_model(&manager, move |_me, manager, event, ctx| {
            let FileBasedMCPManagerEvent::InitialGlobalMcpScanComplete { wait_server_uuids } =
                event
            else {
                return;
            };
            if let Some(sender) = tx.take() {
                let _ = sender.send(wait_server_uuids.clone());
            }
            ctx.unsubscribe_from_model(&manager);
        });

        Either::Left(async move {
            match rx.with_timeout(timeout).await {
                Ok(Ok(wait_uuids)) => wait_uuids,
                Ok(Err(Canceled)) => {
                    log::warn!(
                        "Initial global file-based MCP scan subscription dropped early; proceeding without"
                    );
                    vec![]
                }
                Err(TimeoutError) => {
                    log::warn!(
                        "Timed out waiting for the initial global file-based MCP scan to complete; proceeding without"
                    );
                    vec![]
                }
            }
        })
    }
}
