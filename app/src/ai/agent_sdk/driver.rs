// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::future::Future;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ai::skills::{parse_skills_dirs_env, read_skills_for_skills_dirs, resolve_skills_dirs};
use anyhow::Context as _;
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::{self, Either, FusedFuture};
use oneshot::{Canceled, Receiver};
use uuid::Uuid;
use warp_cli::agent::{Harness, HarnessTransport, OutputFormat};
use warp_cli::mcp::MCPSpec;
use warp_core::features::FeatureFlag;
use warp_core::{safe_debug, safe_error, safe_info};
use warp_errors::{report_error, report_if_error};
use warp_managed_secrets::ManagedSecretValue;
use warpui::r#async::{FutureExt, TimeoutError};
use warpui::{Entity, ModelContext, ModelHandle, ModelSpawner, SingletonEntity};

use crate::ai::agent::conversation::AIConversationId;
use crate::ai::agent::conversation::ConversationStatus;
use crate::ai::agent::{
    AIAgentExchange, AIAgentInput, AIAgentOutput, AIAgentOutputStatus, CancellationReason,
    FinishedAIAgentOutput, RenderableAIError, TransientNetworkErrorKind,
};
use crate::ai::agent_events::DisabledAgentEventStreamClient;
use crate::ai::agent_sdk::driver::harness::exit_escalation::{
    ExitEscalation, ExitEscalationAction, ExitEscalationEvent, driver_result_after_harness_run,
};
use crate::ai::agent_sdk::driver::harness::{
    HarnessKind, HarnessRunner, ResolvedMCPServers, SavePoint, ThirdPartyHarness, harness_env_vars,
    task_env_vars,
};
use crate::ai::ambient_agents::{
    AmbientAgentTaskId, AmbientConversationStatus, conversation_output_status_from_conversation,
};
use crate::ai::blocklist::agent_view::AgentViewEntryOrigin;
use crate::ai::blocklist::hooks::turn::ended_turn_stops_settled;
use crate::ai::blocklist::{
    BlocklistAIHistoryEvent, BlocklistAIHistoryModel, BlocklistAIPermissions,
    ConversationStatusUpdate,
};
use crate::ai::execution_profiles::profiles::AIExecutionProfilesModel;
use crate::ai::llms::{LLMId, LLMPreferences};
use crate::ai::mcp::parsing::{ParsedTemplatableMCPServerResult, normalize_mcp_json, resolve_json};
use crate::ai::mcp::templatable_manager::TemplatableMCPServerManagerEvent;
use crate::ai::mcp::{
    FileBasedMCPManager, FileBasedMCPManagerEvent, JSONMCPServer, MCPServerState,
    TemplatableMCPServerInstallation, TemplatableMCPServerManager,
};
use crate::ai::skills::SkillManager;
use crate::auth::AuthStateProvider;
use crate::server::ids::{ServerId, SyncId};
use crate::terminal::cli_agent_sessions::plugin_manager::{
    CliAgentPluginManager, plugin_manager_for,
};
use crate::terminal::cli_agent_sessions::{
    CLIAgentSessionStatus, CLIAgentSessionsModel, CLIAgentSessionsModelEvent,
};
use crate::terminal::model::BlockId;

pub(crate) mod harness;
mod harness_output_monitor;
pub(crate) mod hooks;
pub(super) mod output;
pub(crate) mod terminal;

use terminal::TerminalDriverEvent;

const MCP_SERVER_STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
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
const HARNESS_SAVE_INTERVAL: Duration = Duration::from_secs(30);
/// Delay after the initial exit request before retrying with the harness's
/// follow-up input (e.g. Claude's confirmation-dialog dismissal). Sent
/// unconditionally, without waiting to see whether it's needed.
const HARNESS_EXIT_FOLLOWUP_DELAY: Duration = Duration::from_secs(1);
/// Delay after the follow-up retry before giving up on a graceful exit and
/// force-killing the harness's process group. Together with
/// `HARNESS_EXIT_FOLLOWUP_DELAY` this bounds the whole escalation ladder to
/// ~15s from the initial exit request.
const HARNESS_EXIT_FORCE_KILL_DELAY: Duration = Duration::from_secs(14);
/// Timeout for individual harness auth preflight commands.
const PREFLIGHT_CHECK_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const WARP_DRIVE_SYNC_TIMEOUT: Duration = Duration::from_secs(60);
/// Maximum time to wait for an automatic error resume before propagating the error.
/// If no follow-up status arrives within this window, the driver terminates with the
/// original error so the CLI does not hang indefinitely.
///
/// This is re-armed per recovery attempt: a recovery that lands flips the conversation
/// back to `InProgress`, which cancels the deadline, and a subsequent failure schedules a
/// fresh one. So it bounds a single attempt, not the whole recovery chain — but a single
/// attempt's wait (including the recovery backoff) still has to fit inside it.
pub(crate) const AUTO_RESUME_TIMEOUT: Duration = Duration::from_secs(120);
/// Signals to Claude child-harness hooks that Warp already owns the background
/// message-listener lifecycle, so the plugin should reuse the shared state
/// files instead of spawning and cleaning up its own listener.
///
/// When this variable is absent, the Claude plugin falls back to its legacy
/// self-managed listener path so older Warp builds and standalone plugin
/// invocations keep working.
pub(crate) const OZ_MESSAGE_LISTENER_MANAGED_EXTERNALLY_ENV: &str =
    "OZ_MESSAGE_LISTENER_MANAGED_EXTERNALLY";
/// Warp-branded name for the same signal, injected alongside the `OZ_` one with the same value.
pub(crate) const WARP_MESSAGE_LISTENER_MANAGED_EXTERNALLY_ENV: &str =
    "WARP_MESSAGE_LISTENER_MANAGED_EXTERNALLY";
/// Optional root directory for the per-session Claude message-listener state
/// that Warp and the Claude hook scripts share.
pub(crate) const OZ_MESSAGE_LISTENER_STATE_ROOT_ENV: &str = "OZ_MESSAGE_LISTENER_STATE_ROOT";
/// Warp-branded name for the same state root, injected alongside the `OZ_` one.
pub(crate) const WARP_MESSAGE_LISTENER_STATE_ROOT_ENV: &str = "WARP_MESSAGE_LISTENER_STATE_ROOT";
// Keep exporting the legacy `OZ_PARENT_*` names to child hooks until the
// external Claude plugin has fully migrated to the canonical
// `OZ_MESSAGE_LISTENER_*` names.
const LEGACY_OZ_PARENT_LISTENER_MANAGED_EXTERNALLY_ENV: &str =
    "OZ_PARENT_LISTENER_MANAGED_EXTERNALLY";
const LEGACY_OZ_PARENT_STATE_ROOT_ENV: &str = "OZ_PARENT_STATE_ROOT";

/// IdleTimeoutSender is wrapper around a sender that signals when a run is done after
/// an idle timeout. Used for both Oz runs and third-party harnesses.
///
/// We use a generation-based approach to cancel timers instead of storing timer handles:
///
/// - `tx_cell` holds the completion sender; taking it ensures we only complete once.
/// - `timer_generation` starts at 0 and is incremented each time we want to cancel
///   existing timers and potentially start a new one. When a timer fires, it checks
///   if its generation still matches the current generation. If not, the timer was
///   "cancelled" by a newer timer and should not complete the conversation.
///
/// This approach avoids the complexity of storing and cancelling timer handles,
/// while allowing multiple events to safely race without double-completion.
struct IdleTimeoutSender<T: Send + 'static> {
    tx_cell: Arc<Mutex<Option<oneshot::Sender<T>>>>,
    generation: Arc<AtomicUsize>,
}

impl<T: Send + 'static> Clone for IdleTimeoutSender<T> {
    fn clone(&self) -> Self {
        Self {
            tx_cell: Arc::clone(&self.tx_cell),
            generation: Arc::clone(&self.generation),
        }
    }
}

impl<T: Send + 'static> IdleTimeoutSender<T> {
    fn new(tx: oneshot::Sender<T>) -> Self {
        Self {
            tx_cell: Arc::new(Mutex::new(Some(tx))),
            generation: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// End the run by sending `value` immediately.
    fn end_run_now(&self, value: T) {
        if let Ok(mut guard) = self.tx_cell.lock()
            && let Some(sender) = guard.take()
        {
            let _ = sender.send(value);
        }
    }

    /// End the run after `timeout` by sending `value`, unless cancelled before then.
    fn end_run_after(&self, timeout: Duration, value: T) {
        // Increment the generation counter to invalidate any existing timers,
        // then capture the new generation for our timer to check against.
        let current_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let tx_cell = Arc::clone(&self.tx_cell);
        let generation = Arc::clone(&self.generation);

        // Spawn a background thread that will complete the oneshot after the idle timeout,
        // unless a follow-up query resets the timer (by bumping the generation counter).
        thread::spawn(move || {
            thread::sleep(timeout);

            // Check if our timer generation is still current. If not, a follow-up
            // query or other activity has "cancelled" this timer by bumping the generation.
            if generation.load(Ordering::SeqCst) != current_gen {
                return;
            }
            if let Ok(mut guard) = tx_cell.lock()
                && let Some(sender) = guard.take()
            {
                // Send the value after the idle timeout expires.
                let _ = sender.send(value);
            }
        });
    }

    /// Cancel any pending idle timers.
    fn cancel_idle_timeout(&self) {
        if self.generation.load(Ordering::SeqCst) > 0 {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Options for initializing the agent driver.
pub struct AgentDriverOptions {
    /// Initial working directory for the agent's terminal session.
    pub working_dir: PathBuf,
    /// Secrets to inject into the agent's terminal session.
    pub secrets: HashMap<String, ManagedSecretValue>,
    /// ID of the task being executed.
    pub task_id: Option<AmbientAgentTaskId>,
    /// Parent run ID for child-agent flows, if this task was spawned by another run.
    pub parent_run_id: Option<String>,
    /// Whether the agent run should share its session.
    pub should_share: bool,
    /// How long to keep the session alive after the agent run completes, if at all.
    pub idle_on_complete: Option<Duration>,
    /// Selected execution harness for this run.
    pub selected_harness: Harness,
    /// How the selected harness is driven. Only used for non-Oz harnesses.
    pub harness_transport: HarnessTransport,
    /// Model ID for the selected harness. Only used for non-Oz harnesses.
    pub third_party_harness_model_id: Option<String>,
    /// Fail the run when MCP servers fail to start, instead of continuing
    /// without the unavailable servers.
    pub strict_mcp_startup: bool,
    /// MCP server startup timeout override.
    pub mcp_startup_timeout: Option<Duration>,
    /// The agent hooks the run's execution configuration selected.
    pub(crate) hooks: hooks::RunHooks,
}

/// `AgentDriver` is a model for driving an ambient Warp agent to completion.
///
/// Its primary responsibility is to configure a headless terminal pane and execute an AI query within it.
pub struct AgentDriver {
    terminal_driver: ModelHandle<terminal::TerminalDriver>,
    working_dir: PathBuf,

    /// Secrets available to the running agent.
    /// - Secrets are injected as environment variables when the terminal session is created.
    /// - Secrets are passed to MCP servers during spawning.
    secrets: Arc<HashMap<String, ManagedSecretValue>>,

    /// Env vars passed to the terminal session, including resolved secrets, cloud
    /// provider vars, task vars, and sandbox flags. Passed to
    /// `build_runner` so harnesses can look up resolved secret values
    /// without re-deriving precedence.
    resolved_env_vars: Arc<HashMap<OsString, OsString>>,

    output_format: OutputFormat,

    // The associated task ID for this agent run, if any.
    task_id: Option<AmbientAgentTaskId>,

    /// Harness adapter for the running agent. This is only set if:
    /// - The harness has started successfully.
    /// - We're using a third-party harness.
    /// In the future, we _may_ use the harness abstraction for the Oz agent as well.
    harness: Option<Arc<dyn HarnessRunner>>,

    // Optional idle timeout after completion. If set, the process will stay alive for follow-ups
    // and exit after this period of inactivity.
    idle_on_complete: Option<Duration>,
    third_party_harness_model_id: Option<String>,
    /// Whether MCP server startup failures are fatal for the run.
    strict_mcp_startup: bool,
    /// How long to wait for MCP servers to start before degrading (or failing,
    /// in strict mode).
    mcp_startup_timeout: Duration,
    /// The agent hooks the run's execution configuration selected.
    hooks: hooks::RunHooks,
}

pub(crate) enum SDKConversationOutputStatus {
    Success,
    Error { error: RenderableAIError },
    Cancelled { reason: CancellationReason },
    Blocked { blocked_action: String },
}

impl SDKConversationOutputStatus {
    pub fn into_result(self) -> Result<(), AgentDriverError> {
        match self {
            SDKConversationOutputStatus::Success => Ok(()),
            SDKConversationOutputStatus::Error { error } => {
                Err(AgentDriverError::ConversationError { error })
            }
            // NOTE: this doesn't happen in the SDK (yet) because CTRL+C kills the whole program.
            SDKConversationOutputStatus::Cancelled { reason } => {
                Err(AgentDriverError::ConversationCancelled { reason })
            }
            SDKConversationOutputStatus::Blocked { blocked_action } => {
                Err(AgentDriverError::ConversationBlocked { blocked_action })
            }
        }
    }
}

/// Task configuration for running an agent.
#[derive(Debug)]
pub struct Task {
    /// The prompt for the agent.
    pub prompt: AgentRunPrompt,
    pub model: Option<LLMId>,
    /// ID of the profile to run as (SyncId string). If None, use the default profile.
    pub profile: Option<String>,
    /// MCP server specifications to start prior to execution.
    pub mcp_specs: Vec<MCPSpec>,
    /// Which harness to use for executing the agent run.
    pub harness: HarnessKind,
}

/// Prompt that we initialize an agent driver with.
#[derive(Debug, Clone)]
pub enum AgentRunPrompt {
    /// Prompt is provided locally (already resolved to a plain string).
    Local(String),
}

#[derive(Debug, thiserror::Error)]
pub enum AgentDriverError {
    #[error("Terminal session is not available.")]
    TerminalUnavailable,
    #[error("Invalid runtime state - please file a bug report.")]
    InvalidRuntimeState,
    #[error("Requested MCP server not found: {0}")]
    MCPServerNotFound(uuid::Uuid),
    #[error("Failed to start MCP servers: {}", .details.join("; "))]
    MCPStartupFailed {
        /// One line per unavailable server (e.g. "'datadog' failed to start:
        /// connection refused").
        details: Vec<String>,
    },
    #[error("Failed to parse MCP server JSON: {0}")]
    MCPJsonParseError(String),
    #[error("Strict agent hook sources could not be loaded: {}", .details.join("; "))]
    HookSourcesUnavailable {
        /// One line per strict source that could not take part in the run.
        details: Vec<String>,
    },
    #[error(
        "This run has agent hooks, which only the Oz harness runs, but its harness is {harness}"
    )]
    HooksRequireOzHarness { harness: String },
    #[error("This run has agent hooks, but this build of ZapNG cannot run them")]
    HooksUnsupportedByThisBuild,
    #[error("MCP server configuration is missing required variables")]
    MCPMissingVariables,
    #[error(
        "MCP server '{server_name}' references secret(s) that are not available to this run: {}",
        .secret_names.join(", ")
    )]
    MCPUnresolvedSecrets {
        server_name: String,
        secret_names: Vec<String>,
    },
    #[error("Agent profile \"{0}\" not found")]
    ProfileError(String),
    #[error("Local user state is unavailable. Restart ZapNG and try again.")]
    NotLoggedIn,
    #[error("Saved prompt not found for id {0}")]
    AIWorkflowNotFound(String),
    #[error("Terminal bootstrap failed")]
    BootstrapFailed {
        #[source]
        error: terminal::BootstrapError,
    },
    #[error("Error syncing ZapNG Drive")]
    WarpDriveSyncFailed,
    #[error("Requested environment not found: {0}")]
    EnvironmentNotFound(String),
    #[error("Environment setup failed: {0}")]
    EnvironmentSetupFailed(String),

    #[error("Could not resolve working directory {}", path.display())]
    InvalidWorkingDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{error}")]
    ConversationError { error: RenderableAIError },
    #[error("Conversation was canceled: {reason}")]
    ConversationCancelled { reason: CancellationReason },
    #[error("The agent got stuck waiting for user confirmation on the action: {blocked_action}")]
    ConversationBlocked { blocked_action: String },
    /// The shell process exited while an environment setup command was
    /// running (e.g. the command ran `exit`), so the run cannot continue.
    /// `command` is the (secret-redacted) command that was in flight (or
    /// most recently submitted) when the shell died.
    #[error(
        "The shell exited during setup command `{command}`, so the run could not continue. \
         Check the setup commands for this environment."
    )]
    SetupCommandExitedShell { command: String },
    #[error("Timed out refreshing team metadata")]
    TeamMetadataRefreshTimeout,
    #[error("{0}")]
    SkillResolutionFailed(String),
    #[error("Failed to build agent configuration")]
    ConfigBuildFailed(#[source] anyhow::Error),
    #[error("Failed to initialize AWS Bedrock credentials: {0}")]
    AwsBedrockCredentialsFailed(String),
    #[error("Harness command exited with code {exit_code}")]
    HarnessCommandFailed {
        exit_code: i32,
        output: Option<String>,
    },
    #[error("Harness '{harness}' setup failed: {reason}")]
    HarnessSetupFailed { harness: String, reason: String },
    #[error("Harness '{harness}' config setup failed")]
    HarnessConfigSetupFailed {
        harness: String,
        #[source]
        error: anyhow::Error,
    },
    #[error("Harness '{harness}' auth preflight failed")]
    HarnessAuthCheckFailed {
        harness: String,
        /// Stderr/stdout captured from the failing command, for logs.
        detail: String,
    },
    #[error("Harness '{harness}' reported a runtime failure matching '{pattern}'")]
    HarnessRuntimeFailureDetected {
        harness: String,
        /// The originating needle from `runtime_error_patterns` that hit.
        pattern: String,
        /// Matching row(s) from the harness block, trimmed and capped.
        excerpt: String,
    },
    /// The harness did not exit within the graceful-shutdown escalation
    /// ladder (`run_harness`'s exit request, follow-up retry, and force-kill)
    /// and had to be forcibly terminated.
    #[error(
        "Harness '{harness}' did not exit within the graceful shutdown window and was \
         forcibly terminated."
    )]
    HarnessExitTimedOut { harness: String },
}

impl From<warpui::ModelDropped> for AgentDriverError {
    fn from(_: warpui::ModelDropped) -> Self {
        AgentDriverError::InvalidRuntimeState
    }
}

impl AgentDriver {
    pub fn new(
        options: AgentDriverOptions,
        ctx: &mut ModelContext<Self>,
    ) -> Result<Self, AgentDriverError> {
        let AgentDriverOptions {
            working_dir,
            task_id,
            parent_run_id,
            should_share,
            idle_on_complete,
            secrets,
            selected_harness,
            harness_transport,
            third_party_harness_model_id,
            strict_mcp_startup,
            mcp_startup_timeout,
            hooks,
        } = options;

        safe_info!(
            safe: ("Initializing agent driver: share={should_share}, idle_on_complete={idle_on_complete:?}"),
            full: (
                "Initializing agent driver: share={should_share}, idle_on_complete={idle_on_complete:?}, working_dir={}",
                working_dir.display()
            )
        );

        // ZapNG 启动时会初始化本地用户;走到这里说明本地 auth singleton 未正确初始化。
        if !AuthStateProvider::as_ref(ctx).get().is_logged_in() {
            return Err(AgentDriverError::NotLoggedIn);
        }

        let mut env_vars = build_secret_env_vars(&secrets);

        env_vars.extend(task_env_vars(
            task_id.as_ref(),
            parent_run_id.as_deref(),
            selected_harness,
        ));
        env_vars.extend(harness_env_vars(
            selected_harness,
            harness_transport,
            third_party_harness_model_id.as_deref(),
        ));

        // Signal to third-party harnesses (e.g. Claude Code) that we're in a sandbox
        // so they allow root execution with permissive flags.
        if warp_isolation_platform::detect().is_some() {
            env_vars.insert(OsString::from("IS_SANDBOX"), OsString::from("1"));
        }

        let resolved_env_vars = Arc::new(env_vars);

        let terminal_driver = terminal::TerminalDriver::create(
            terminal::TerminalDriverOptions {
                working_dir: working_dir.clone(),
                env_vars: HashMap::clone(&resolved_env_vars),
                should_share,
                task_id,
            },
            ctx,
        )?;

        // Subscribe to TerminalDriver events for task-specific handling.
        ctx.subscribe_to_model(&terminal_driver, |me, _, event, _| {
            me.handle_terminal_driver_event(event);
        });

        Ok(Self {
            terminal_driver,
            working_dir,
            secrets: Arc::new(secrets),
            resolved_env_vars,
            output_format: OutputFormat::default(),
            task_id,
            harness: None,
            idle_on_complete,
            third_party_harness_model_id,
            strict_mcp_startup,
            mcp_startup_timeout: mcp_startup_timeout.unwrap_or(MCP_SERVER_STARTUP_TIMEOUT),
            hooks,
        })
    }

    /// Builds a driver over an existing terminal for tests that drive a full run.
    #[cfg(test)]
    pub(crate) fn new_for_test(
        working_dir: PathBuf,
        terminal_driver: ModelHandle<terminal::TerminalDriver>,
        _ctx: &mut ModelContext<Self>,
    ) -> Self {
        Self {
            terminal_driver,
            working_dir,
            secrets: Arc::new(HashMap::new()),
            resolved_env_vars: Arc::new(HashMap::new()),
            output_format: OutputFormat::default(),
            task_id: None,
            harness: None,
            idle_on_complete: None,
            third_party_harness_model_id: None,
            strict_mcp_startup: false,
            mcp_startup_timeout: MCP_SERVER_STARTUP_TIMEOUT,
            hooks: hooks::RunHooks::default(),
        }
    }

    pub fn set_output_format(&mut self, output_format: OutputFormat) {
        self.output_format = output_format;
    }

    pub fn run(
        &mut self,
        task: Task,
        ctx: &mut ModelContext<Self>,
    ) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
        self.subscribe_to_hook_runtime_events(ctx);
        let (tx, rx) = oneshot::channel();
        let foreground = ctx.spawner();

        ctx.spawn(
            async move {
                let result = Self::run_internal(task, foreground.clone()).await;

                let result = driver_result_after_harness_run(result);
                if tx.send(result).is_err() {
                    report_error!("Caller did not wait for agent driver to finish");
                }
            },
            |_, _, _| {},
        );

        let task_id = self.task_id;

        async move {
            if let Some(ref task_id) = task_id {
                log::info!("Executing task {task_id}");
            }

            match rx.await {
                Ok(result) => result,
                Err(Canceled) => {
                    log::error!("Agent driver exited abruptly");
                    Err(AgentDriverError::InvalidRuntimeState)
                }
            }
        }
    }

    /// Check that the working directory exists. Since it's user-specified, we don't automatically
    /// create the directory (in case they made a typo).
    fn check_working_dir(&self) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
        let working_dir = self.working_dir.clone();
        async move {
            match async_fs::metadata(&working_dir).await {
                Ok(metadata) => {
                    if metadata.is_dir() {
                        Ok(())
                    } else {
                        Err(AgentDriverError::InvalidWorkingDirectory {
                            path: working_dir.to_owned(),
                            source: io::ErrorKind::NotADirectory.into(),
                        })
                    }
                }
                Err(err) => Err(AgentDriverError::InvalidWorkingDirectory {
                    path: working_dir.to_owned(),
                    source: err,
                }),
            }
        }
    }

    /// Resolve MCP specs into a map of MCP name to `JSONMCPServer` for use in
    /// third-party harnesses. Each spec is fully resolved (secrets applied, templates
    /// rendered) so harnesses can serialize directly into their native config format.
    fn resolve_mcp_specs_to_json(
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
    fn resolve_mcp_specs(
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
    fn start_profile_mcp_servers(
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
        self.start_mcp_servers(&profile_allowlist, ctx)
    }

    fn get_mcp_servers_to_start(
        &self,
        uuids: &[uuid::Uuid],
        ctx: &mut ModelContext<Self>,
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
        &self,
        servers: HashMap<Uuid, String>,
        ctx: &mut ModelContext<Self>,
    ) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
        // If no servers to wait for, complete immediately.
        if servers.is_empty() {
            return Either::Right(future::ready(Ok(())));
        }

        // Stall for user-configured timeout, else 20 seconds (configured in [`AgentDriverOptions`]).
        let timeout = self.mcp_startup_timeout;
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

    /// Fold an MCP startup result into `degraded`, propagating any error that
    /// is fatal regardless of the strict MCP startup setting.
    fn collect_mcp_degradation(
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
    async fn handle_mcp_startup_result(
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

    fn spawn_inactive_servers(
        &self,
        servers_to_start: HashSet<Uuid>,
        ctx: &mut ModelContext<Self>,
    ) {
        let templatable_mcp_manager = TemplatableMCPServerManager::handle(ctx);
        templatable_mcp_manager.update(ctx, |manager, ctx| {
            for uuid in servers_to_start {
                manager.spawn_server(uuid, ctx);
            }
        });
    }

    fn start_mcp_servers(
        &self,
        uuids: &[uuid::Uuid],
        ctx: &mut ModelContext<Self>,
    ) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
        let servers_to_start = match self.get_mcp_servers_to_start(uuids, ctx) {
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
        let wait = self.wait_for_mcp_servers_started(named_servers, ctx);

        self.spawn_inactive_servers(servers_to_start, ctx);

        Either::Left(wait)
    }

    /// Start ephemeral MCP servers from inline JSON specifications.
    /// These servers are not persisted and exist only for the duration of the agent run.
    fn start_ephemeral_mcp_servers(
        &self,
        installations: Vec<TemplatableMCPServerInstallation>,
        ctx: &mut ModelContext<Self>,
    ) -> impl Future<Output = Result<(), AgentDriverError>> + use<> {
        if installations.is_empty() {
            return Either::Right(future::ready(Ok(())));
        }
        let (installations, mut unresolved_failures) =
            Self::apply_secrets_to_ephemeral_mcp_installations(installations, &self.secrets);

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
        let wait = self.wait_for_mcp_servers_started(named_servers, ctx);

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
    fn wait_for_initial_global_file_based_mcp_scan(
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

    fn wait_for_file_based_mcps_running(
        &self,
        uuids: Vec<Uuid>,
        ctx: &mut ModelContext<Self>,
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
                        log::info!(
                            "All file-based MCP servers reached a terminal state; proceeding"
                        );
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

    /// Load skills from the `WARP_SKILL_DIRS` environment variable as personal (home) tier skills.
    ///
    /// `WARP_SKILL_DIRS` is a comma-separated list of paths; each entry is itself a skills directory
    /// whose **direct children** are expected to be skill folders containing `SKILL.md`. Relative
    /// entries are resolved against the driver's working directory — not the process's current
    /// working directory, which environment preparation may have changed (e.g. by cd-ing into a
    /// cloned repo). Skills loaded this way behave identically to `~/.agents/skills` personal
    /// skills—always in scope, regardless of the current working directory.
    ///
    /// Invalid, missing, or unreadable entries are skipped with a warning; an unset or empty
    /// variable is a no-op.
    async fn load_skills_dirs(foreground: &ModelSpawner<Self>) {
        let dirs = parse_skills_dirs_env();
        if dirs.is_empty() {
            return;
        }
        log::info!(
            "WARP_SKILL_DIRS: loading skills from {} directories",
            dirs.len()
        );
        let load_result = foreground
            .spawn(move |me, ctx| {
                let dirs = resolve_skills_dirs(&me.working_dir, dirs);
                let skills = read_skills_for_skills_dirs(&dirs);
                if skills.is_empty() {
                    log::info!("WARP_SKILL_DIRS: no skills found");
                } else {
                    log::info!("WARP_SKILL_DIRS: loaded {} skill(s)", skills.len());
                }
                SkillManager::handle(ctx).update(ctx, |manager, _| {
                    manager.add_skills_dirs_skills(skills);
                });
            })
            .await;
        if let Err(err) = load_result {
            log::warn!("Failed to load WARP_SKILL_DIRS skills: {err}");
        }
    }

    /// Runs the agent to completion.
    /// Driving the agent mostly requires main-thread UI framework updates, but using `async` and
    /// a `ModelSpawner` lets us express the high-level process linearly rather than in a
    /// series of callbacks and state machine updates.
    async fn run_internal(
        task: Task,
        foreground: ModelSpawner<Self>,
    ) -> Result<(), AgentDriverError> {
        safe_debug!(
            safe: ("Running agent driver"),
            full: ("Running agent driver for query `{:?}`", task.prompt)
        );

        foreground
            .spawn(|me, _| me.check_working_dir())
            .await?
            .await?;

        // IMPORTANT: Wait for the terminal session to bootstrap before starting MCP servers.
        // Some of the initializations are necessary for the MCP servers to start correctly.
        //
        // Why: MCP server startup can happen before we actually execute the agent prompt. For
        // `TransportType::CLIServer` MCPs we currently depend on `AISettings.mcp_execution_path`,
        // which is populated as part of terminal bootstrap. Waiting for the session bootstrap
        // here avoids a subtle race where MCP spawn runs with an unset PATH and then the driver
        // only fails via a timeout.
        foreground
            .spawn(|me, ctx| {
                me.terminal_driver
                    .update(ctx, |driver, _| driver.wait_for_session_bootstrapped())
            })
            .await?
            .await
            .map_err(|error| AgentDriverError::BootstrapFailed { error })?;

        // The server rejects hooks on an agent whose harness is not Oz; a run that still has
        // them fails before any setup work rather than running without them.
        match &task.harness {
            HarnessKind::Oz => {}
            HarnessKind::ThirdParty(_) | HarnessKind::Unsupported(_) => {
                let has_hooks = foreground
                    .spawn(|me, _| !me.hooks.sources.is_empty())
                    .await?;
                if has_hooks {
                    return Err(AgentDriverError::HooksRequireOzHarness {
                        harness: format!("{:?}", task.harness),
                    });
                }
            }
        }

        // For the Oz harness only: set up MCP servers, model overrides, and profile information.
        if matches!(task.harness, HarnessKind::Oz) {
            // Resolve MCP specs into existing server UUIDs and ephemeral installations.
            let mcp_specs = task.mcp_specs.clone();
            let (existing_uuids, ephemeral_installations) = foreground
                .spawn(move |_, _| Self::resolve_mcp_specs(&mcp_specs))
                .await??;

            // Start any requested existing MCP servers first.
            log::info!(
                "Starting {} existing and {} ephemeral MCP servers",
                existing_uuids.len(),
                ephemeral_installations.len()
            );

            // Run both startup phases even when one degrades, collecting
            // degradation details so non-strict runs can continue with
            // whichever servers did start.
            let mut degraded = Vec::new();
            if !existing_uuids.is_empty() {
                let result = foreground
                    .spawn(move |me, ctx| me.start_mcp_servers(&existing_uuids, ctx))
                    .await?
                    .await;
                Self::collect_mcp_degradation(result, &mut degraded)?;
            }
            // Start ephemeral MCP servers from inline JSON specs.
            if !ephemeral_installations.is_empty() {
                let result = foreground
                    .spawn(move |me, ctx| {
                        me.start_ephemeral_mcp_servers(ephemeral_installations, ctx)
                    })
                    .await?
                    .await;
                Self::collect_mcp_degradation(result, &mut degraded)?;
            }
            let mcp_startup_result = if degraded.is_empty() {
                Ok(())
            } else {
                Err(AgentDriverError::MCPStartupFailed { details: degraded })
            };
            Self::handle_mcp_startup_result(mcp_startup_result, &foreground).await?;
            let profile = task.profile.clone();
            foreground
                .spawn(move |me, ctx| me.configure_terminal(profile, ctx))
                .await??;

            if let Some(model_id) = task.model.clone() {
                foreground
                    .spawn(move |me, ctx| me.set_base_model_override(model_id, ctx))
                    .await??;
            }

            let profile_mcp_startup_result = foreground
                .spawn(|me, ctx| me.start_profile_mcp_servers(ctx))
                .await?
                .await;
            Self::handle_mcp_startup_result(profile_mcp_startup_result, &foreground).await?;
        }

        // Load any skills requested through WARP_SKILL_DIRS before the agent runs.
        Self::load_skills_dirs(&foreground).await;

        // Run the harness with a prompt
        match task.harness {
            HarnessKind::Oz => {
                // Join global file-based MCP startup immediately before the first Oz turn so it
                // can overlap preceding setup without omitting tools from the first request.
                let initial_global_scan = foreground
                    .spawn(|me, ctx| {
                        me.wait_for_initial_global_file_based_mcp_scan(
                            MCP_SERVER_STARTUP_TIMEOUT,
                            ctx,
                        )
                    })
                    .await?
                    .await;
                foreground
                    .spawn(move |me, ctx| {
                        me.wait_for_file_based_mcps_running(initial_global_scan, ctx)
                    })
                    .await?
                    .await;

                // Load the run's agent hooks before its first request. ZapNG's driver has no
                // Factory repository checkout, so no repository hook sources are added here.
                foreground
                    .spawn(|me, ctx| me.prepare_hooks_for_run(ctx))
                    .await?;
                foreground
                    .spawn(|me, ctx| me.load_hook_sources_for_run(ctx))
                    .await??;

                let conversation_status = foreground
                    .spawn(move |me, ctx| me.execute_run(task.prompt, ctx))
                    .await?
                    .await
                    .map_err(|_| {
                        report_error!("Subscription dropped before agent finished");
                        AgentDriverError::InvalidRuntimeState
                    })?;

                // Pause before returning to make sure that all conversation events are transmitted before the session is closed.
                // TODO: This is a bit of a bandaid fix, and it would be better if we explicitly waited for the session to end before terminating.
                // The way we could do that is through having the driver wait for all in-flight streams to be finished before terminating
                // and then call stop_sharing_session when they're done. To know when streams are finished, we would need to modify start_ordered_terminal_events_listener
                // to send a message when the streams are finished, flushed, and the websocket is disconnected. For now, we'll just sleep for a second, as this seems
                // to be enough time for the streams to be finished and the events to be flushed.
                warpui::r#async::Timer::after(Duration::from_secs(1)).await;

                conversation_status.into_result()
            }
            HarnessKind::ThirdParty(harness) => {
                let harness_exit_rx = Self::setup_harness(harness.as_ref(), &foreground).await?;
                let runner = Self::prepare_harness(
                    &task.prompt,
                    &task.mcp_specs,
                    harness.as_ref(),
                    &foreground,
                )
                .await?;
                Self::run_preflight_checks(harness.as_ref(), &foreground).await?;

                let runtime_error_patterns = harness.runtime_error_patterns_for_run();
                let runtime_error_patterns: Vec<&str> =
                    runtime_error_patterns.iter().map(String::as_str).collect();
                Self::run_harness(
                    runner,
                    &runtime_error_patterns,
                    &foreground,
                    harness_exit_rx,
                )
                .await
            }
            HarnessKind::Unsupported(harness) => Err(AgentDriverError::HarnessSetupFailed {
                harness: harness.to_string(),
                reason: format!(
                    "The {harness} harness is only supported for local child agent launches."
                ),
            }),
        }
    }

    /// Run the authentication preflight check for a third-party harness.
    ///
    /// Uses `execute_command` so the check appears as a collapsible block in
    /// the shared session UI, mirroring how environment setup commands
    /// surface.
    async fn run_preflight_checks(
        harness: &dyn ThirdPartyHarness,
        foreground: &ModelSpawner<Self>,
    ) -> Result<(), AgentDriverError> {
        let harness_name = harness.cli_agent().command_prefix().to_owned();

        if let Some(cmd) = harness.auth_check_command() {
            log::info!("Running auth check for {harness_name}: {cmd}");
            Self::run_single_preflight(&cmd, &harness_name, foreground).await?;
        }

        Ok(())
    }

    /// Run a single preflight check command and return an error if it fails.
    async fn run_single_preflight(
        command: &str,
        harness_name: &str,
        foreground: &ModelSpawner<Self>,
    ) -> Result<(), AgentDriverError> {
        let cmd = command.to_owned();
        let start_future = foreground
            .spawn(move |me, ctx| {
                me.terminal_driver
                    .update(ctx, |driver, ctx| driver.execute_command(&cmd, ctx))
            })
            .await??;

        let command_handle = start_future.await?;
        let block_id = command_handle.block_id().clone();

        let exit_code = match command_handle.with_timeout(PREFLIGHT_CHECK_TIMEOUT).await {
            Err(TimeoutError) => {
                log::error!("Preflight auth check timed out for {harness_name}");
                return Err(AgentDriverError::HarnessAuthCheckFailed {
                    harness: harness_name.to_owned(),
                    detail: "command timed out".to_owned(),
                });
            }
            Ok(result) => result?,
        };

        if !exit_code.was_successful() {
            let output_text = Self::fetch_preflight_block_output(&block_id, foreground).await;
            let detail = if output_text.is_empty() {
                format!("exit code {}", exit_code.value())
            } else {
                format!("exit code {}: {}", exit_code.value(), output_text)
            };
            safe_error!(
                safe: (
                    "Preflight auth check failed for {harness_name} (exit code {})",
                    exit_code.value()
                ),
                full: ("Preflight auth check failed for {harness_name}. {detail}")
            );
            return Err(AgentDriverError::HarnessAuthCheckFailed {
                harness: harness_name.to_owned(),
                detail,
            });
        }

        log::info!("Preflight auth check passed for {harness_name}");
        Ok(())
    }

    async fn fetch_preflight_block_output(
        block_id: &BlockId,
        foreground: &ModelSpawner<Self>,
    ) -> String {
        let block_id = block_id.clone();
        let plaintext = foreground
            .spawn(move |me, ctx| {
                me.terminal_driver
                    .as_ref(ctx)
                    .block_output_plaintext(&block_id, ctx)
            })
            .await;
        match plaintext {
            Ok(Some(text)) => text.trim().to_owned(),
            Ok(None) | Err(_) => String::new(),
        }
    }

    /// Sets up the third-party harness by subscribing to CLI session events and
    /// installing the Warp plugin and platform plugin, if applicable.
    ///
    /// Returns a oneshot receiver that fires when the harness should exit
    /// (either immediately on completion or after the idle-on-complete timeout).
    async fn setup_harness(
        harness: &dyn ThirdPartyHarness,
        foreground: &ModelSpawner<Self>,
    ) -> Result<oneshot::Receiver<()>, AgentDriverError> {
        let (exit_tx, exit_rx) = oneshot::channel();
        let harness_exit = IdleTimeoutSender::new(exit_tx);

        // Harnesses that report progress through the native conversation instead of a CLI agent
        // session have no hook plugin to install; the conversation's own status drives their
        // idle window instead.
        if !harness.drives_cli_agent_session() {
            foreground
                .spawn(move |me, ctx| {
                    me.subscribe_to_native_conversation_status_events(harness_exit, ctx)
                })
                .await?;
            return Ok(exit_rx);
        }

        // Subscribe to CLI agent session events so we can update the task
        // state as the harness emits stop/blocked notifications.
        foreground
            .spawn(move |me, ctx| me.subscribe_to_cli_agent_session_events(harness_exit, ctx))
            .await?;

        // Install plugins before running the harness command.
        let plugin_manager: Option<Box<dyn CliAgentPluginManager>> =
            plugin_manager_for(harness.cli_agent());
        if let Some(manager) = plugin_manager
            && let Err(e) = manager.install().await
        {
            log::warn!("Plugin installation failed (continuing): {e}");
        }

        Ok(exit_rx)
    }

    /// Configure a third-party harness for execution. This will set `self.harness` and
    /// return a handle to the harness runner.
    async fn prepare_harness(
        prompt: &AgentRunPrompt,
        mcp_specs: &[MCPSpec],
        harness: &dyn ThirdPartyHarness,
        foreground: &ModelSpawner<Self>,
    ) -> Result<Arc<dyn harness::HarnessRunner>, AgentDriverError> {
        let (working_dir, task_id, agent_event_stream_client, terminal_driver) = foreground
            .spawn(|me, _| {
                if me.harness.is_some() {
                    log::error!(
                        "Attempted to prepare a third-party harness, but one was already configured"
                    );
                    return Err(AgentDriverError::InvalidRuntimeState);
                }

                Ok((
                    me.working_dir.clone(),
                    me.task_id,
                    Arc::new(DisabledAgentEventStreamClient),
                    me.terminal_driver.clone(),
                ))
            })
            .await
            .map_err(|_| AgentDriverError::InvalidRuntimeState)
            .flatten()?;

        let AgentRunPrompt::Local(prompt_text) = prompt;
        let system_prompt: Option<String> = None;
        let resumption_prompt: Option<String> = None;

        let (secrets, third_party_harness_model_id) = foreground
            .spawn(|me, _| {
                (
                    Arc::clone(&me.secrets),
                    me.third_party_harness_model_id.clone(),
                )
            })
            .await
            .map_err(|_| AgentDriverError::InvalidRuntimeState)?;

        // Clone the raw secrets before the MCP closure consumes the Arc, so the
        // harness can read structured fields (e.g. OpenAI `base_url`) directly.
        let secrets_for_harness = Arc::clone(&secrets);

        // Resolve MCP specs into harness-native JSON format.
        let mcp_specs = mcp_specs.to_vec();
        let resolved_mcp_servers = foreground
            .spawn(move |_, ctx| Self::resolve_mcp_specs_to_json(&mcp_specs, &secrets, ctx))
            .await
            .map_err(|_| AgentDriverError::InvalidRuntimeState)?;
        let resolved_mcp_servers = ResolvedMCPServers {
            configs: resolved_mcp_servers?,
            warp_ids: HashMap::new(),
            installation_ids: HashMap::new(),
        };
        if !resolved_mcp_servers.configs.is_empty() {
            log::info!(
                "Resolved {} MCP server(s) for third-party harness",
                resolved_mcp_servers.configs.len()
            );
        }

        let resolved_env_vars = foreground
            .spawn(|me, _| Arc::clone(&me.resolved_env_vars))
            .await
            .map_err(|_| AgentDriverError::InvalidRuntimeState)?;

        let runner: Arc<dyn HarnessRunner> = harness
            .build_runner(
                prompt_text,
                system_prompt.as_deref(),
                resumption_prompt.as_deref(),
                &working_dir,
                task_id,
                agent_event_stream_client,
                terminal_driver,
                &resolved_env_vars,
                &secrets_for_harness,
                &resolved_mcp_servers,
                third_party_harness_model_id.as_deref(),
            )?
            .into();

        let stored_runner = runner.clone();
        foreground
            .spawn(move |me, _| me.harness = Some(stored_runner))
            .await?;

        Ok(runner)
    }

    /// Execute a configured external harness in the terminal.
    ///
    /// The `harness_exit_rx` oneshot fires when the subscription determines it's
    /// time to exit (either immediately on completion or after the idle timeout).
    ///
    /// While the harness runs, a background scanner watches its block for
    /// known runtime failure substrings (e.g. invalid API key, exhausted
    /// credits). If one is detected we send `/exit` to the harness and
    /// synthesize a [`AgentDriverError::HarnessRuntimeFailureDetected`]
    /// failure, which `report_driver_error` reports to the server with the
    /// same `AuthenticationRequired` error code used by the auth preflight.
    async fn run_harness(
        runner: Arc<dyn harness::HarnessRunner>,
        runtime_error_patterns: &[&str],
        foreground: &ModelSpawner<Self>,
        harness_exit_rx: oneshot::Receiver<()>,
    ) -> Result<(), AgentDriverError> {
        let harness_name = runner.harness_name().to_owned();

        // Start the third-party harness.
        let command_handle = runner.start(foreground).await?;
        let block_id = command_handle.block_id().clone();
        let mut command_handle = command_handle.fuse();
        let mut harness_exit_rx = harness_exit_rx.fuse();

        let scanner_fut = harness_output_monitor::watch_block_for_errors(
            block_id.clone(),
            runtime_error_patterns,
            foreground,
        )
        .fuse();
        futures::pin_mut!(scanner_fut);

        // Detected runtime error, if any. Promoted to the final return
        // value below after final-save + cleanup run.
        let mut detected_runtime_failure: Option<harness_output_monitor::DetectedHarnessError> =
            None;

        // Periodically save the conversation while the command is running and handle
        // exiting gracefully once the idle timeout elapses.
        let command_result = loop {
            futures::select! {
                exit_code = command_handle => break exit_code,
                _ = warpui::r#async::Timer::after(HARNESS_SAVE_INTERVAL).fuse() => {
                    log::debug!("Triggering periodic save of harness conversation data");
                    report_if_error!(runner
                        .save_conversation(SavePoint::Periodic, foreground)
                        .await
                        .context("Failed to save harness conversation (periodic)"));
                }
                _ = harness_exit_rx => {
                    let start_event = ExitEscalationEvent::ShutdownRequested {
                        awaiting_input: Self::session_blocked_on_needs_input(foreground).await,
                    };
                    break Self::escalate_harness_exit(
                        runner.as_ref(),
                        &harness_name,
                        start_event,
                        &mut command_handle,
                        foreground,
                    )
                    .await;
                }
                detected = scanner_fut => {
                    if let Some(error) = detected {
                        log::warn!(
                            "Runtime failure detected for {harness_name}: pattern={}, excerpt={}",
                            error.pattern,
                            error.excerpt,
                        );
                        let session_status = foreground
                            .spawn(|me, ctx| {
                                let view_id =
                                    me.terminal_driver.as_ref(ctx).terminal_view().id();
                                CLIAgentSessionsModel::handle(ctx)
                                    .as_ref(ctx)
                                    .session(view_id)
                                    .map(|session| session.status.clone())
                            })
                            .await
                            .ok()
                            .flatten();
                        if harness_output_monitor::should_suppress_runtime_failure(
                            session_status.as_ref(),
                        ) {
                            log::info!(
                                "Ignoring runtime failure for {harness_name}: \
                                 session already marked Success or Failed via plugin \
                                 (pattern={}, excerpt={})",
                                error.pattern,
                                error.excerpt,
                            );
                        } else {
                            detected_runtime_failure = Some(error);
                            break Self::escalate_harness_exit(
                                runner.as_ref(),
                                &harness_name,
                                ExitEscalationEvent::ScannerDetected,
                                &mut command_handle,
                                foreground,
                            )
                            .await;
                        }
                    }
                    // When the schedule exhausts without a hit, the `Fuse`
                    // wrapper makes this branch stay Pending forever, so
                    // we don't busy-loop.
                }
            }
        };

        let failure_output = match command_result.as_ref() {
            Ok(exit_code) if !exit_code.was_successful() => {
                Self::fetch_harness_failure_output(&block_id, foreground).await
            }
            Ok(_) | Err(_) => None,
        };
        // Final save after the command finishes.
        log::debug!("Triggering final save of harness conversation data");
        report_if_error!(
            runner
                .save_conversation(SavePoint::Final, foreground)
                .await
                .context("Failed to save harness conversation (final)")
        );
        report_if_error!(
            runner
                .cleanup(foreground)
                .await
                .context("Failed to clean up harness runtime state")
        );

        // A runtime failure detected mid-run takes precedence over the
        // harness's own exit code: surface the actionable detail rather
        // than a generic "exit code N".
        if let Some(error) = detected_runtime_failure {
            return Err(AgentDriverError::HarnessRuntimeFailureDetected {
                harness: harness_name,
                pattern: error.pattern,
                excerpt: error.excerpt,
            });
        }

        let exit_code = command_result?;
        log::debug!("Agent harness exited with status {exit_code}");
        if exit_code.was_successful() {
            Ok(())
        } else {
            Err(AgentDriverError::HarnessCommandFailed {
                exit_code: exit_code.value(),
                output: failure_output,
            })
        }
    }

    async fn fetch_harness_failure_output(
        block_id: &BlockId,
        foreground: &ModelSpawner<Self>,
    ) -> Option<String> {
        let block_id = block_id.clone();
        foreground
            .spawn(move |me, ctx| {
                me.terminal_driver
                    .as_ref(ctx)
                    .block_output_plaintext(&block_id, ctx)
            })
            .await
            .ok()
            .flatten()
            .map(|output| harness::prepare_harness_failure_output(&output))
            .filter(|output| !output.is_empty())
    }

    /// `/exit`, then a follow-up Enter after [`HARNESS_EXIT_FOLLOWUP_DELAY`],
    /// then a best-effort force-kill after [`HARNESS_EXIT_FORCE_KILL_DELAY`].
    /// Returns as soon as the command handle resolves, or after the force-kill
    /// attempt, without waiting to prove the process exited.
    async fn escalate_harness_exit(
        runner: &dyn harness::HarnessRunner,
        harness_name: &str,
        start_event: ExitEscalationEvent,
        mut command_handle: &mut (
                 impl FusedFuture<Output = Result<warp_core::command::ExitCode, AgentDriverError>>
                 + Unpin
             ),
        foreground: &ModelSpawner<Self>,
    ) -> Result<warp_core::command::ExitCode, AgentDriverError> {
        let mut escalation = ExitEscalation::new();
        match escalation.on_event(start_event) {
            ExitEscalationAction::SendExit => {}
            ExitEscalationAction::ForceKillAndFinish => {
                return Self::force_kill_and_report_timeout(harness_name, 1, foreground).await;
            }
            ExitEscalationAction::SendFollowup
            | ExitEscalationAction::Finish
            | ExitEscalationAction::Ignore => {
                log::error!(
                    "Harness exit ladder started in an unexpected state for {harness_name}"
                );
                return Err(AgentDriverError::InvalidRuntimeState);
            }
        }

        log::info!(
            "Ambient agent CLI lifecycle: event=harness_exit_attempt \
             harness={harness_name} attempt=1 method=exit"
        );
        report_if_error!(
            runner
                .exit(foreground)
                .await
                .context("Failed to exit harness")
        );

        let resolved = futures::select! {
            exit_code = command_handle => Some(exit_code),
            _ = warpui::r#async::Timer::after(HARNESS_EXIT_FOLLOWUP_DELAY).fuse() => None,
        };
        if let Some(exit_code) = resolved {
            let _ = escalation.on_event(ExitEscalationEvent::CommandExited);
            return exit_code;
        }

        match escalation.on_event(ExitEscalationEvent::FollowupDeadlineElapsed) {
            ExitEscalationAction::SendFollowup => {}
            ExitEscalationAction::SendExit
            | ExitEscalationAction::ForceKillAndFinish
            | ExitEscalationAction::Finish
            | ExitEscalationAction::Ignore => {
                log::error!("Harness exit ladder missed follow-up transition for {harness_name}");
                return Err(AgentDriverError::InvalidRuntimeState);
            }
        }

        log::info!(
            "Ambient agent CLI lifecycle: event=harness_exit_attempt \
             harness={harness_name} attempt=2 method=exit_followup"
        );
        report_if_error!(
            runner
                .exit_followup(foreground)
                .await
                .context("Failed to send harness exit follow-up")
        );

        let resolved = futures::select! {
            exit_code = command_handle => Some(exit_code),
            _ = warpui::r#async::Timer::after(HARNESS_EXIT_FORCE_KILL_DELAY).fuse() => None,
        };
        if let Some(exit_code) = resolved {
            let _ = escalation.on_event(ExitEscalationEvent::CommandExited);
            return exit_code;
        }

        match escalation.on_event(ExitEscalationEvent::ForceKillDeadlineElapsed) {
            ExitEscalationAction::ForceKillAndFinish => {}
            ExitEscalationAction::SendExit
            | ExitEscalationAction::SendFollowup
            | ExitEscalationAction::Finish
            | ExitEscalationAction::Ignore => {
                log::error!("Harness exit ladder missed force-kill transition for {harness_name}");
                return Err(AgentDriverError::InvalidRuntimeState);
            }
        }

        Self::force_kill_and_report_timeout(harness_name, 3, foreground).await
    }

    async fn force_kill_and_report_timeout(
        harness_name: &str,
        attempt: u8,
        _foreground: &ModelSpawner<Self>,
    ) -> Result<warp_core::command::ExitCode, AgentDriverError> {
        log::warn!(
            "Ambient agent CLI lifecycle: event=harness_exit_attempt \
             harness={harness_name} attempt={attempt} method=timeout"
        );
        // The terminal model does not expose the shell's process group here, so the
        // ladder ends with the bounded timeout rather than a force-kill.
        Err(AgentDriverError::HarnessExitTimedOut {
            harness: harness_name.to_owned(),
        })
    }

    async fn session_blocked_on_needs_input(foreground: &ModelSpawner<Self>) -> bool {
        foreground
            .spawn(|me, ctx| {
                let view_id = me.terminal_driver.as_ref(ctx).terminal_view().id();
                CLIAgentSessionsModel::handle(ctx)
                    .as_ref(ctx)
                    .session(view_id)
                    .is_some_and(|session| session.is_blocked_on_needs_input())
            })
            .await
            .unwrap_or(false)
    }

    /// Configure the active terminal session with the specified profile.
    fn configure_terminal(
        &self,
        profile: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), AgentDriverError> {
        let terminal_id = self.terminal_driver.as_ref(ctx).terminal_view().id();

        if let Some(profile) = profile {
            let server_id = ServerId::try_from(profile.as_str())
                .map_err(|_| AgentDriverError::ProfileError(profile.clone()))?;
            let sync_id = SyncId::ServerId(server_id);
            AIExecutionProfilesModel::handle(ctx).update(ctx, |model, ctx| {
                if let Some(profile_id) = model.get_profile_id_by_sync_id(&sync_id) {
                    model.set_active_profile(terminal_id, profile_id, ctx);
                } else {
                    return Err(AgentDriverError::ProfileError(profile.clone()));
                }
                Ok(())
            })?;
        }

        Ok(())
    }

    fn set_base_model_override(
        &self,
        model_id: LLMId,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), AgentDriverError> {
        let terminal_view_id = self.terminal_driver.as_ref(ctx).terminal_view().id();
        log::info!("Selecting base agent model {model_id} (from agent driver)");

        LLMPreferences::handle(ctx).update(ctx, |preferences, ctx| {
            preferences.update_preferred_agent_mode_llm(&model_id, terminal_view_id, ctx);
        });
        Ok(())
    }

    /// Execute an AI run in the terminal session and wait for it to complete.
    ///
    /// Conversation output is streamed as it's available.
    /// Ends a run whose conversation settled on a status that ends it, now or after the idle
    /// window for that status. Read from live state, since the decision can follow the status
    /// change by the time its stop hooks took: a conversation that is under way again by then is
    /// left alone.
    fn end_run_for_settled_conversation(
        &mut self,
        conversation_id: AIConversationId,
        run_exit: IdleTimeoutSender<SDKConversationOutputStatus>,
        ctx: &mut ModelContext<Self>,
    ) {
        let history_model = BlocklistAIHistoryModel::as_ref(ctx);
        let Some(conversation) = history_model.conversation(&conversation_id) else {
            log::warn!("No conversation with id {conversation_id} to end the run for");
            return;
        };
        let status = conversation.status();
        if !(status.is_done() || status.is_blocked()) {
            log::info!(
                "Ambient agent idle lifecycle: event=run_exit_skipped task_id={:?} reason=conversation_under_way_again status={status:?}",
                self.task_id
            );
            return;
        }
        let Some(conversation_status) = conversation_output_status_from_conversation(conversation)
        else {
            return;
        };
        let output_status = match conversation_status {
            AmbientConversationStatus::Success => SDKConversationOutputStatus::Success,
            AmbientConversationStatus::Cancelled { reason } => {
                SDKConversationOutputStatus::Cancelled { reason }
            }
            AmbientConversationStatus::Error { error } => {
                SDKConversationOutputStatus::Error { error }
            }
            AmbientConversationStatus::Blocked { blocked_action } => {
                SDKConversationOutputStatus::Blocked { blocked_action }
            }
        };
        self.end_run_with_status(&run_exit, output_status);
    }

    /// Ends the run now, or after the idle window for its outcome.
    fn end_run_with_status(
        &self,
        run_exit: &IdleTimeoutSender<SDKConversationOutputStatus>,
        output_status: SDKConversationOutputStatus,
    ) {
        match output_status {
            SDKConversationOutputStatus::Success
            | SDKConversationOutputStatus::Blocked { .. }
            | SDKConversationOutputStatus::Cancelled { .. } => {
                // Whether to keep the process alive after completion is controlled by the
                // `warp agent run --idle-on-complete[=<DURATION>]` flag.
                if let Some(idle_timeout) = self.idle_on_complete {
                    if idle_timeout.is_zero() {
                        run_exit.cancel_idle_timeout();
                        run_exit.end_run_now(output_status);
                    } else {
                        run_exit.end_run_after(idle_timeout, output_status);
                    }
                } else {
                    run_exit.end_run_now(output_status);
                }
            }
            // Errors here are terminal: in-flight recoveries surface as TransientError.
            SDKConversationOutputStatus::Error { .. } => {
                log::info!(
                    "Ambient agent idle lifecycle: event=run_completion_immediate task_id={:?} outcome=error",
                    self.task_id
                );
                run_exit.end_run_now(output_status);
            }
        }
    }

    fn execute_run(
        &self,
        task_prompt: AgentRunPrompt,
        ctx: &mut ModelContext<Self>,
    ) -> Receiver<SDKConversationOutputStatus> {
        // Create a oneshot channel to signal task completion.
        let (tx, rx) = oneshot::channel();
        let run_exit = IdleTimeoutSender::new(tx);

        // Subscribe before the conversation starts.
        let history_model_handle = BlocklistAIHistoryModel::handle(ctx);
        let terminal_id = self.terminal_driver.as_ref(ctx).terminal_view().id();
        let mut written_conversation_id = false;

        // Create shared storage for the conversation ID
        let conversation_id_cell = Arc::new(Mutex::new(Option::<String>::None));
        let conversation_id_cell_for_handler = Arc::clone(&conversation_id_cell);

        ctx.subscribe_to_model(&history_model_handle, move |me, _, event, ctx| {
            if event.terminal_surface_id().is_some_and(|id| id != terminal_id) {
                return;
            }

            match event {
                BlocklistAIHistoryEvent::UpdatedTodoList { .. } => {
                    // TODO: Log TODO list updates.
                }
                BlocklistAIHistoryEvent::AppendedExchange {
                    exchange_id,
                    conversation_id,
                    ..
                } => {
                    let Some(conversation) = BlocklistAIHistoryModel::as_ref(ctx)
                        .conversation(conversation_id)
                    else {
                        log::warn!("Invalid conversation ID: {conversation_id:?}");
                        return;
                    };

                    let Some(exchange) = conversation.exchange_with_id(*exchange_id) else {
                        log::warn!("Invalid exchange ID: {exchange_id:?}");
                        return;
                    };

                    // When a new exchange is appended, we should already have its inputs available.
                    report_if_error!(me
                        .write_exchange_inputs(exchange)
                        .context("Failed to write exchange inputs"));

                    // Reset the idle timer only if we've already scheduled one.
                    // This handles the case where a follow-up query creates new exchanges after
                    // the conversation has finished and an idle timer was set.
                    run_exit.cancel_idle_timeout();
                }
                BlocklistAIHistoryEvent::UpdatedStreamingExchange {
                    exchange_id,
                    conversation_id,
                    ..
                } => {
                    // Get conversation data first to avoid borrowing conflicts
                    let history_model = BlocklistAIHistoryModel::handle(ctx);
                    let conversation_data = history_model.as_ref(ctx).conversation(conversation_id)
                        .and_then(|conv| {
                            let token = conv.server_conversation_token().map(|t| t.as_str().to_string());
                            let exchange = conv.exchange_with_id(*exchange_id)?;
                            Some((token, exchange))
                        });
                    let Some((token_opt, exchange)) = conversation_data else {
                        log::warn!("Invalid conversation or exchange ID: {conversation_id:?}, {exchange_id:?}");
                        return;
                    };

                    if !written_conversation_id
                        && let Some(token) = token_opt {
                            report_if_error!(output::with_stdout_buffered(|buf| match me.output_format {
                                OutputFormat::Json | OutputFormat::Ndjson => output::json::conversation_started(&token, buf),
                                OutputFormat::Text | OutputFormat::Pretty => output::text::conversation_started(&token, buf),
                            }).context("Failed to write conversation ID"));
                            written_conversation_id = true;

                            if let Ok(mut guard) = conversation_id_cell_for_handler.lock() {
                                *guard = Some(token);
                            }
                        }

                    // Once the outputs are fully streamed from the server, write them to stdout.
                    if exchange.output_status.is_finished() {
                        report_if_error!(me
                            .write_exchange_output(exchange)
                            .context("Failed to write exchange output"));
                    }

                }

                BlocklistAIHistoryEvent::UpdatedConversationStatus { terminal_surface_id: conversation_terminal_id, conversation_id, update, new_status } => {
                    if *conversation_terminal_id != terminal_id {
                        return;
                    }
                    let history_model = BlocklistAIHistoryModel::as_ref(ctx);
                    let Some(conversation) = history_model.conversation(conversation_id) else {
                        log::warn!("No active conversation for terminal view {conversation_terminal_id} with id {conversation_id}");
                        return;
                    };

                    // Events are delivered once the update that caused them is over, by which
                    // time the status can have changed again (a denied action sets `InProgress`
                    // on the way to the failure a hook asked for). The later change has an
                    // event of its own, and that one decides; acting on this one would read
                    // the later status before its stop hooks were recorded.
                    if conversation.status() != new_status {
                        return;
                    }

                    if conversation.status().is_in_progress() {
                        // Conversation resumed or a new one started; cancel any pending idle timeout.
                        run_exit.cancel_idle_timeout();
                        return;
                    }

                    if conversation.status().is_transient_error() {
                        // An automatic recovery is in flight. Don't terminate yet, but bound
                        // the wait so the CLI doesn't hang if it never completes; a successful
                        // recovery returns to InProgress, which cancels this deadline.
                        log::info!(
                            "Ambient agent idle lifecycle: event=idle_timeout_scheduled task_id={:?} terminal_view_id={terminal_id:?} timeout={AUTO_RESUME_TIMEOUT:?} outcome=automatic_resume_pending",
                            me.task_id
                        );
                        let error = conversation
                            .root_task_exchanges()
                            .last()
                            .and_then(|exchange| match &exchange.output_status {
                                AIAgentOutputStatus::Finished {
                                    finished_output: FinishedAIAgentOutput::Error { error, .. },
                                } => Some(error.clone()),
                                _ => None,
                            })
                            .unwrap_or_else(|| {
                                RenderableAIError::transient_network_error(
                                    false,
                                    false,
                                    TransientNetworkErrorKind::MissingExchangeError,
                                )
                            });
                        run_exit.end_run_after(
                            AUTO_RESUME_TIMEOUT,
                            SDKConversationOutputStatus::Error { error },
                        );
                        return;
                    }

                    // A turn that was cancelled or failed fires its stop hooks after its status
                    // is set; the run ends once they are done, so a hook that records every
                    // turn's end sees the last one. The controller records the stop from this
                    // same event, but which of the two sees the event first is not fixed, so it
                    // is recorded here as well before asking whether there is one to wait for.
                    if let ConversationStatusUpdate::Changed { prev_status } = update {
                        let controller = me
                            .terminal_driver
                            .as_ref(ctx)
                            .terminal_view()
                            .as_ref(ctx)
                            .ai_controller()
                            .clone();
                        controller.update(ctx, |controller, ctx| {
                            controller.stop_ended_turn(*conversation_id, prev_status, new_status, ctx);
                        });
                    }
                    if let Some(stops_settled) = ended_turn_stops_settled(*conversation_id, ctx) {
                        log::info!(
                            "Ambient agent idle lifecycle: event=run_exit_deferred task_id={:?} terminal_view_id={terminal_id:?} reason=turn_stop_hooks",
                            me.task_id
                        );
                        let conversation_id = *conversation_id;
                        let run_exit = run_exit.clone();
                        ctx.spawn(stops_settled, move |me, _, ctx| {
                            me.end_run_for_settled_conversation(conversation_id, run_exit, ctx);
                        });
                    }
                }

                BlocklistAIHistoryEvent::SetActiveConversation { .. } => {
                    // Continuing an existing conversation should reset the idle timer.
                    run_exit.cancel_idle_timeout();
                }
                BlocklistAIHistoryEvent::StartedNewConversation { .. }
                | BlocklistAIHistoryEvent::ReassignedExchange { .. }
                | BlocklistAIHistoryEvent::ClearedConversationsForTerminalSurface { .. }
                | BlocklistAIHistoryEvent::UpdatedAutoexecuteOverride { .. }
                | BlocklistAIHistoryEvent::SplitConversation { .. }
                | BlocklistAIHistoryEvent::RemoveConversation { .. }
                | BlocklistAIHistoryEvent::DeletedConversation { .. }
                | BlocklistAIHistoryEvent::RestoredConversations { .. }
                | BlocklistAIHistoryEvent::CreatedSubtask { .. }
                | BlocklistAIHistoryEvent::UpgradedTask { .. }
                | BlocklistAIHistoryEvent::UpdatedConversationTitle { .. }
                | BlocklistAIHistoryEvent::UpdatedConversationMetadata { .. }
                | BlocklistAIHistoryEvent::ClearedActiveConversation { .. }
                | BlocklistAIHistoryEvent::UpdatedConversationArtifacts { .. }
                | BlocklistAIHistoryEvent::ConversationAgentIdAssigned { .. }
                | BlocklistAIHistoryEvent::ConversationTransferredBetweenTerminalSurfaces { .. } => (),
            }
        });

        // ZapNG 不同步 plan 到 ZapNG Drive,原 "plan_artifact_created" CLI 输出依赖云 notebook_link,
        // 这里不再订阅 AIDocumentModel 的 SaveStatusUpdated 事件。

        // Submit the AI query.
        self.terminal_driver.update(ctx, |td, ctx| {
            td.with_terminal_view(ctx, |terminal, ctx| {
                let AgentRunPrompt::Local(prompt_str) = task_prompt;
                if FeatureFlag::AgentView.is_enabled() {
                    terminal.enter_agent_view(
                        Some(prompt_str),
                        None,
                        AgentViewEntryOrigin::Cli,
                        ctx,
                    );
                } else {
                    terminal.set_ai_input_mode_with_query(Some(&prompt_str), ctx);
                    terminal
                        .input()
                        .update(ctx, |input, ctx| input.input_enter(ctx));
                }
            })
        });

        rx
    }

    /// Write the inputs to an exchange to stdout.
    fn write_exchange_inputs(&self, exchange: &AIAgentExchange) -> io::Result<()> {
        output::with_stdout_buffered(|buf| {
            for input in &exchange.input {
                self.write_input(buf, input)?;
            }
            Ok(())
        })
    }

    /// Write the outputs of an exchange to stdout.
    fn write_exchange_output(&self, exchange: &AIAgentExchange) -> io::Result<()> {
        let Some(shared) = exchange.output_status.output() else {
            return Ok(());
        };
        let output = shared.get();

        output::with_stdout_buffered(|buf| self.write_output(buf, &output))
    }

    /// Format an agent input for display.
    fn write_input<W: Write>(&self, w: &mut W, input: &AIAgentInput) -> io::Result<()> {
        match self.output_format {
            OutputFormat::Json | OutputFormat::Ndjson => output::json::format_input(input, w),
            OutputFormat::Text | OutputFormat::Pretty => output::text::format_input(input, w),
        }
    }

    /// Format an agent output for display.
    fn write_output<W: Write>(&self, w: &mut W, output: &AIAgentOutput) -> io::Result<()> {
        match self.output_format {
            OutputFormat::Json | OutputFormat::Ndjson => output::json::format_output(output, w),
            OutputFormat::Text | OutputFormat::Pretty => output::text::format_output(output, w),
        }
    }

    /// Subscribe to the singleton `CLIAgentSessionsModel` so that idle-on-complete
    /// timers are driven by CLI agent session status changes.
    ///
    /// Task state reporting is handled centrally by `TaskStatusSyncModel`;
    /// the driver only registers the `terminal_view_id → task_id` mapping
    /// so that the sync model can look up the task for each session.
    fn subscribe_to_cli_agent_session_events(
        &self,
        harness_exit: IdleTimeoutSender<()>,
        ctx: &mut ModelContext<Self>,
    ) {
        let terminal_view_id = self.terminal_driver.as_ref(ctx).terminal_view().id();

        ctx.subscribe_to_model(
            &CLIAgentSessionsModel::handle(ctx),
            move |me, _, event, ctx| match event {
                CLIAgentSessionsModelEvent::StatusChanged {
                    terminal_view_id: event_tid,
                    status,
                    ..
                } => {
                    if *event_tid != terminal_view_id {
                        return;
                    }

                    // Drive idle-on-complete timer for the harness exit signal.
                    match status {
                        CLIAgentSessionStatus::Success
                        | CLIAgentSessionStatus::Failed { .. }
                        | CLIAgentSessionStatus::Blocked { .. } => {
                            if let Some(idle_timeout) = me.idle_on_complete {
                                if idle_timeout.is_zero() {
                                    harness_exit.cancel_idle_timeout();
                                    harness_exit.end_run_now(());
                                } else {
                                    harness_exit.end_run_after(idle_timeout, ());
                                }
                            } else {
                                harness_exit.end_run_now(());
                            }
                        }
                        CLIAgentSessionStatus::InProgress => {
                            harness_exit.cancel_idle_timeout();
                        }
                    }
                }
                CLIAgentSessionsModelEvent::SessionUpdated {
                    terminal_view_id: event_tid,
                    ..
                } => {
                    if *event_tid != terminal_view_id {
                        return;
                    }

                    let Some(runner) = me.harness.clone() else {
                        return;
                    };
                    let spawner = ctx.spawner();
                    ctx.spawn(
                        async move {
                            log::debug!(
                                "Triggering post-turn harness session update from CLI agent event"
                            );
                            report_if_error!(
                                runner.handle_session_update(&spawner).await.context(
                                    "Failed to update harness state from CLI session event"
                                )
                            );
                            log::debug!("Triggering post-turn save of harness conversation data");
                            report_if_error!(
                                runner
                                    .save_conversation(SavePoint::PostTurn, &spawner)
                                    .await
                                    .context("Failed to save harness conversation (post-turn)")
                            );
                        },
                        |_, _, _| {},
                    );
                }
                CLIAgentSessionsModelEvent::Started { .. }
                | CLIAgentSessionsModelEvent::InputSessionChanged { .. }
                | CLIAgentSessionsModelEvent::Ended { .. } => {}
            },
        );
    }

    /// Drives the harness exit signal from the status of the driver's bound native
    /// conversation, for harnesses that author that conversation's turns themselves (see
    /// `ConversationDriver::ExternalHarness`).
    fn subscribe_to_native_conversation_status_events(
        &self,
        harness_exit: IdleTimeoutSender<()>,
        ctx: &mut ModelContext<Self>,
    ) {
        let terminal_view_id = self.terminal_driver.as_ref(ctx).terminal_view().id();
        ctx.subscribe_to_model(&BlocklistAIHistoryModel::handle(ctx), move |me, _, event, ctx| {
            let BlocklistAIHistoryEvent::UpdatedConversationStatus {
                conversation_id,
                terminal_surface_id,
                update: ConversationStatusUpdate::Changed { .. },
                new_status,
            } = event
            else {
                return;
            };
            if *terminal_surface_id != terminal_view_id {
                return;
            }
            let bound_conversation_id = me
                .terminal_driver
                .as_ref(ctx)
                .terminal_view()
                .as_ref(ctx)
                .ai_controller()
                .as_ref(ctx)
                .native_prompt_conversation_id();
            if bound_conversation_id != Some(*conversation_id) {
                return;
            }
            let is_settling_turn = me
                .harness
                .as_ref()
                .is_some_and(|runner| runner.is_settling_turn());
            if is_settling_turn && !matches!(new_status, ConversationStatus::InProgress) {
                log::info!(
                    "Ambient agent harness lifecycle: event=idle_exit_deferred task_id={:?} conversation_id={conversation_id} status={new_status:?} reason=turn_settling",
                    me.task_id
                );
                return;
            }
            match new_status {
                ConversationStatus::InProgress => {
                    log::info!(
                        "Ambient agent harness lifecycle: event=idle_timeout_cancel_requested task_id={:?} conversation_id={conversation_id} trigger=turn_in_progress",
                        me.task_id
                    );
                    harness_exit.cancel_idle_timeout();
                }
                ConversationStatus::Success
                | ConversationStatus::Cancelled
                | ConversationStatus::Blocked { .. } => {
                    log::info!(
                        "Ambient agent harness lifecycle: event=turn_settled task_id={:?} conversation_id={conversation_id} idle_window={:?}",
                        me.task_id,
                        me.idle_on_complete
                    );
                    match me.idle_on_complete {
                        Some(window) if !window.is_zero() => {
                            harness_exit.end_run_after(window, ())
                        }
                        _ => harness_exit.end_run_now(()),
                    }
                }
                ConversationStatus::Error => {
                    log::info!(
                        "Ambient agent harness lifecycle: event=run_completion_immediate task_id={:?} conversation_id={conversation_id} outcome=error",
                        me.task_id
                    );
                    harness_exit.end_run_now(());
                }
                ConversationStatus::TransientError => {}
            }
        });
    }

    /// Handle events re-emitted by the `TerminalDriver`.
    fn handle_terminal_driver_event(&mut self, event: &TerminalDriverEvent) {
        match event {
            TerminalDriverEvent::SlowBootstrap => {
                eprintln!("Warning: Terminal session is slow to bootstrap.");
            }
        }
    }
}

/// Build the env-var map for the agent terminal session from managed secrets.
///
/// Invariant: the server resolves at most one typed auth secret per harness, so
/// env-var collisions between typed secrets cannot occur in practice.
///
/// Precedence order:
/// 1. Worker-injected process env (already non-empty in `std::env`). Never overridden.
/// 2. Typed auth secrets (`AnthropicApiKey`, `AnthropicBedrock*`). Inserted atomically:
///    if any one env var for a typed secret is already worker-injected, the entire
///    secret is skipped.
/// 3. Generic `RawValue` secrets. Skipped on collision with either of the above.
fn build_secret_env_vars(
    secrets: &HashMap<String, ManagedSecretValue>,
) -> HashMap<OsString, OsString> {
    let mut env_vars = HashMap::with_capacity(secrets.len() + 1);

    // Phase 1: Record which env-var names are claimed by typed auth secrets.
    let typed_env_names = typed_secret_env_names(secrets);

    // Phase 2: Insert typed auth secrets atomically.
    for (name, secret) in secrets {
        let entries = typed_secret_entries(secret);
        if entries.is_empty() {
            continue;
        }

        if let Some((conflict, _)) = entries
            .iter()
            .find(|(env_name, _)| std::env::var(env_name).is_ok_and(|v| !v.is_empty()))
        {
            log::warn!(
                "Skipping auth secret '{name}' ({:?}): '{conflict}' is already set \
                 in the process environment",
                secret.secret_type(),
            );
            continue;
        }

        for (env_name, env_value) in entries {
            env_vars.insert(OsString::from(env_name), OsString::from(env_value));
        }
    }

    // Phase 3: Insert generic RawValue secrets, skipping any that collide
    // with worker-injected env vars or typed-secret-claimed names.
    for (name, secret) in secrets {
        let ManagedSecretValue::RawValue { value } = secret else {
            continue;
        };
        let env_name = name.as_str();

        if std::env::var(env_name).is_ok_and(|v| !v.is_empty()) {
            log::warn!("Skipping managed secret {env_name}: already set in environment");
            continue;
        }
        if typed_env_names.contains(env_name) {
            log::warn!("Skipping generic secret '{env_name}': overridden by a typed auth secret");
            continue;
        }

        env_vars.insert(OsString::from(env_name), OsString::from(value.as_str()));
    }

    env_vars
}

/// The env-var names that any typed auth secret in `secrets` will populate.
/// Used for phase-3 collision detection and by the suffix resolver.
fn typed_secret_env_names(secrets: &HashMap<String, ManagedSecretValue>) -> HashSet<&'static str> {
    let mut names = HashSet::new();
    for secret in secrets.values() {
        for (env_name, _) in typed_secret_entries(secret) {
            names.insert(env_name);
        }
    }
    names
}

fn typed_secret_entries(secret: &ManagedSecretValue) -> Vec<(&'static str, &str)> {
    match secret {
        ManagedSecretValue::RawValue { .. } => vec![],
        ManagedSecretValue::AnthropicApiKey { api_key } => {
            vec![("ANTHROPIC_API_KEY", api_key.as_str())]
        }
        ManagedSecretValue::AnthropicBedrockApiKey {
            aws_bearer_token_bedrock,
            aws_region,
        } => vec![
            (
                "AWS_BEARER_TOKEN_BEDROCK",
                aws_bearer_token_bedrock.as_str(),
            ),
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("AWS_REGION", aws_region.as_str()),
        ],
        ManagedSecretValue::AnthropicBedrockAccessKey {
            aws_access_key_id,
            aws_secret_access_key,
            aws_session_token,
            aws_region,
        } => {
            let mut entries = vec![
                ("AWS_ACCESS_KEY_ID", aws_access_key_id.as_str()),
                ("AWS_SECRET_ACCESS_KEY", aws_secret_access_key.as_str()),
                ("CLAUDE_CODE_USE_BEDROCK", "1"),
                ("AWS_REGION", aws_region.as_str()),
            ];
            if let Some(token) = aws_session_token.as_deref() {
                entries.push(("AWS_SESSION_TOKEN", token));
            }
            entries
        }
        ManagedSecretValue::OpenaiApiKey { api_key, .. } => {
            vec![("OPENAI_API_KEY", api_key.as_str())]
        }
    }
}

impl Entity for AgentDriver {
    type Event = ();
}

/// The only reason that `AgentDriver` is a singleton entity is to ensure the UI framework
/// doesn't drop it. Generally, we should not assume there's only one running agent.
impl SingletonEntity for AgentDriver {}

/// Write the run ID to stdout using the appropriate output format.
pub(super) fn write_run_started(run_id: &str, output_format: OutputFormat) {
    report_if_error!(
        output::with_stdout_buffered(|buf| match output_format {
            OutputFormat::Json | OutputFormat::Ndjson => output::json::run_started(run_id, buf),
            OutputFormat::Text | OutputFormat::Pretty => output::text::run_started(run_id, buf),
        })
        .context("Failed to write run ID")
    );
}

#[cfg(test)]
#[path = "driver_tests.rs"]
mod tests;
