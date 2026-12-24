//! Driving third-party harnesses over the Agent Client Protocol.
//!
//! The harness runs as a command in the driver's terminal session, after environment setup, so
//! it inherits the shell state those commands established and shows up as a block in the shared
//! session; its stdio is bridged to the in-process ACP client over a socket (see [`bridge`]). The
//! agent's `session/update` stream is translated into MAA client actions and applied to the
//! driver's native conversation, so viewers and the task status model see an ordinary Warp agent
//! turn.
//!
//! The agent is launched in the driver's own terminal session and bridged over a local socket,
//! so this transport is local-only: the `fs/*` methods act on the driver's file system, which
//! is the agent's. If the bridge ever spans a remote session they must go through the same
//! session-aware file I/O as the native `ReadFiles` / `RequestFileEdits` executors.
//!
//! Local testing: `oz agent run --harness codex --harness-transport acp --share team:view
//! --idle-on-complete 15m --prompt "..."`. For a scripted agent, put a `codex-acp` shim on
//! `PATH` that runs `node app/src/ai/agent_sdk/driver/harness/acp/testdata/fake_agent.mjs`.
mod attachments;
mod bridge;
mod connection;
mod launch;
mod manifest;
mod mapping;
mod mcp_projection;
mod model_config;
mod policy;
mod protocol;
mod resume;
mod turn_driver;
mod turn_failure;

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ai_types::{AIConversationId, AmbientAgentTaskId};
use anyhow::{Context as _, Result, anyhow};
use async_trait::async_trait;
pub(crate) use bridge::run_bridge;
use cloud_object_models::JSONTransportType;
use futures::channel::oneshot;
use futures::stream::FuturesUnordered;
use futures::{FutureExt, future, pin_mut, select};
use parking_lot::Mutex;
use serde_json::Value;
use uuid::Uuid;
use warp_cli::agent::{Harness, HarnessTransport};
use warp_core::channel::ChannelState;
use warp_errors::report_error;
use warp_managed_secrets::ManagedSecretValue;
use warp_multi_agent_api::response_event::StreamFinished;
use warp_multi_agent_api::{ClientAction, ResponseEvent, response_event};
use warp_util::path::{EscapeChar, ShellFamily};
use warpui::r#async::Timer;
use warpui::r#async::executor::Background;
use warpui::{ModelContext, ModelHandle, ModelSpawner, SingletonEntity};

use self::attachments::AttachmentResolver;
use self::bridge::{BridgeListener, bridge_command};
use self::connection::{AcpConnection, RpcError};
use self::launch::AcpLaunchSpec;
use self::manifest::HarnessManifest;
use self::mapping::{AcpTurnMapper, unwrap_codex_shell};
use self::mcp_projection::KnownMcpServers;
use self::model_config::configure_model_and_thinking_through_acp;
use self::policy::{PolicyDecision, PolicyRequest};
use self::protocol::{
    CancelParams, ClientCapabilities, ClientInfo, FsCapabilities, InitializeParams,
    InitializeResponse, McpServer, PROTOCOL_VERSION, PermissionOption, PermissionOptionKind,
    PermissionOutcome, ReadTextFileParams, ReadTextFileResponse, RequestPermissionParams,
    RequestPermissionResponse, SessionCapabilities, SessionRequestMeta, ToolCallFields,
    WriteTextFileParams,
};
use self::resume::{
    PhaseClock, ReopenMethod, ResumeMiss, SessionOrigin, open_session, plan_session,
};
use self::turn_driver::{
    CommandQuestion, EXIT_CANCEL_DEADLINE, STEER_CANCEL_DEADLINE, STEER_SETTLE_DEADLINE,
    TurnCancellation, TurnDriver, TurnHost, TurnState, cancel_deadline,
};
use super::super::terminal::{CommandHandle, TerminalDriver};
use super::super::{AgentDriver, AgentDriverError};
use super::claude_code::{
    default_claude_sessions_to_manual_permission_mode, prepare_claude_environment_config,
};
use super::codex::prepare_codex_environment_config;
use super::gemini::prepare_gemini_environment_config;
use super::pi::prepare_pi_environment_config;
use super::{
    AcpAdapter, HarnessRunner, JSONMCPServer, ResolvedMCPServers, SavePoint, ThirdPartyHarness,
    install_docs_url, pi, validate_cli_installed,
};
use crate::ai::agent::CancellationReason;
use crate::ai::blocklist::{
    BlocklistAIController, ExternalCommandQuestion, ExternalHarnessCancel, ExternalHarnessPrompt,
    ExternalHarnessTurn, ResponseStreamId,
};
use crate::terminal::CLIAgent;

/// Bound on each phase of the handshake: the agent connecting back through the bridge and
/// answering `initialize`, then opening its session (reopening one, or starting a new one after
/// a refused reopening), each counted from the phase's start.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(60);

/// A third-party harness driven over ACP with manifest-defined launch and setup metadata.
pub(super) struct AcpHarness {
    harness: Harness,
    manifest: HarnessManifest,
}

impl AcpHarness {
    /// Whether the adapter this harness would launch is on `path_env`. A sidecar names an
    /// absolute program that was verified when its manifest was read, so it is always present.
    fn acp_adapter_on_path(&self, path_env: &std::ffi::OsStr) -> AcpAdapter {
        let Some(adapter) = &self.manifest.default else {
            return AcpAdapter::Available;
        };
        if adapter
            .programs()
            .any(|program| warp_util::path::resolve_executable_in_path(program, path_env).is_some())
        {
            AcpAdapter::Available
        } else {
            AcpAdapter::Missing
        }
    }

    pub(super) fn new(harness: Harness) -> Result<Self, AgentDriverError> {
        Ok(Self {
            harness,
            manifest: manifest::resolve(harness)?,
        })
    }

    /// The text of the opening turn: every server-composed block that reaches the agent no
    /// other way, folded into the user turn ahead of the prompt itself. The system prompt is
    /// one of them when `system_prompt_in_turn`, unless the harness bootstrap placed it in the
    /// harness's own config.
    fn initial_prompt_text(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        resumption_prompt: Option<&str>,
        system_prompt_in_turn: bool,
    ) -> String {
        let system_prompt_in_turn = match self.harness {
            Harness::Claude | Harness::Oz | Harness::OpenCode | Harness::Unknown => {
                system_prompt.filter(|_| system_prompt_in_turn)
            }
            Harness::Codex | Harness::Gemini | Harness::Pi => None,
        };
        [resumption_prompt, system_prompt_in_turn, Some(prompt)]
            .into_iter()
            .flatten()
            .filter(|part| !part.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// The system prompt for the request that opens the session to carry. Only Claude's goes
    /// there: the harness bootstrap places the other harnesses' in their own config.
    fn session_system_prompt(&self, system_prompt: Option<&str>) -> Option<String> {
        match self.harness {
            Harness::Claude => system_prompt
                .filter(|system_prompt| !system_prompt.trim().is_empty())
                .map(str::to_owned),
            Harness::Codex
            | Harness::Gemini
            | Harness::Pi
            | Harness::Oz
            | Harness::OpenCode
            | Harness::Unknown => None,
        }
    }

    /// Writes the harness's own config files (trust, auth, system prompt) the way the terminal
    /// transport does, so the ACP adapter finds the same environment its CLI would.
    #[allow(clippy::too_many_arguments)]
    fn prepare_harness_environment(
        &self,
        system_prompt: Option<&str>,
        harness_working_dir: &Path,
        resolved_env_vars: &HashMap<OsString, OsString>,
        resolved_secrets: &HashMap<String, ManagedSecretValue>,
        resolved_mcp_servers: &HashMap<String, JSONMCPServer>,
        third_party_harness_model_id: Option<&str>,
    ) -> Result<()> {
        match self.harness {
            Harness::Claude => {
                prepare_claude_environment_config(harness_working_dir, resolved_env_vars)?;
                default_claude_sessions_to_manual_permission_mode()
            }
            // MCP servers are handed to the agent in `session/new`. The model must be pinned
            // before resume because Codex checks the rollout model before ACP config options apply.
            Harness::Codex => prepare_codex_environment_config(
                harness_working_dir,
                system_prompt,
                resolved_env_vars,
                resolved_secrets,
                &HashMap::new(),
                third_party_harness_model_id,
                HarnessTransport::Acp,
            ),
            Harness::Gemini => {
                prepare_gemini_environment_config(harness_working_dir, system_prompt)
            }
            Harness::Pi => prepare_pi_environment_config(
                harness_working_dir,
                system_prompt,
                resolved_env_vars,
                resolved_mcp_servers,
                resolved_secrets,
                third_party_harness_model_id,
            )
            .map(|_| ()),
            Harness::Oz | Harness::OpenCode | Harness::Unknown => Ok(()),
        }
    }
}

#[cfg_attr(not(target_family = "wasm"), async_trait)]
#[cfg_attr(target_family = "wasm", async_trait(?Send))]
impl ThirdPartyHarness for AcpHarness {
    fn harness(&self) -> Harness {
        self.harness
    }

    fn cli_agent(&self) -> CLIAgent {
        match self.harness {
            Harness::Claude => CLIAgent::Claude,
            Harness::Codex => CLIAgent::Codex,
            Harness::Gemini => CLIAgent::Gemini,
            Harness::Pi | Harness::Oz | Harness::OpenCode | Harness::Unknown => CLIAgent::Unknown,
        }
    }

    fn install_docs_url(&self) -> Option<&'static str> {
        install_docs_url(self.harness)
    }

    fn acp_adapter(&self) -> Option<AcpAdapter> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        Some(self.acp_adapter_on_path(&path))
    }

    fn validate(&self) -> Result<(), AgentDriverError> {
        // A sidecar's program was verified when its manifest was read.
        let Some(adapter) = &self.manifest.default else {
            return Ok(());
        };
        // Checked against this process's `PATH`, like the terminal transports do. The bridge
        // picks the name again on the session shell's `PATH`, which is the one that counts.
        if adapter
            .programs()
            .any(|program| warp_util::path::resolve_executable(program).is_some())
        {
            return Ok(());
        }
        validate_cli_installed(adapter.preferred, self.install_docs_url())
    }

    fn auth_check_command(&self) -> Option<String> {
        self.manifest.auth_check_command.clone()
    }

    fn runtime_error_patterns_for_run(&self) -> Vec<String> {
        self.manifest.runtime_error_patterns.clone()
    }

    fn drives_cli_agent_session(&self) -> bool {
        false
    }

    fn build_runner(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        resumption_prompt: Option<&str>,
        harness_working_dir: &Path,
        resume_record: Option<&crate::persistence::HarnessSessionRecord>,
        resume_requested: bool,
        conversation_id: Option<ai_types::AIConversationId>,
        task_id: Option<AmbientAgentTaskId>,
        _agent_event_stream_client: Arc<dyn crate::ai::agent_events::AgentEventStreamClient>,
        terminal_driver: ModelHandle<TerminalDriver>,
        resolved_env_vars: &HashMap<OsString, OsString>,
        resolved_secrets: &HashMap<String, ManagedSecretValue>,
        resolved_mcp_servers: &ResolvedMCPServers,
        third_party_harness_model_id: Option<&str>,
    ) -> Result<Box<dyn HarnessRunner>, AgentDriverError> {
        self.prepare_harness_environment(
            system_prompt,
            harness_working_dir,
            resolved_env_vars,
            resolved_secrets,
            &resolved_mcp_servers.configs,
            third_party_harness_model_id,
        )
        .map_err(|error| AgentDriverError::HarnessConfigSetupFailed {
            harness: self.harness.to_string(),
            error,
        })?;

        let prompt_text = self.initial_prompt_text(prompt, system_prompt, resumption_prompt, true);
        let prompt_text_without_system_prompt =
            self.initial_prompt_text(prompt, system_prompt, resumption_prompt, false);
        let attachments = AttachmentResolver::new();
        Ok(Box::new(AcpHarnessRunner {
            harness: self.harness,
            launch: self.manifest.launch.clone(),
            program_candidates: self.manifest.program_candidates(),
            user_prompt: prompt.to_owned(),
            prompt_text,
            prompt_text_without_system_prompt,
            session_system_prompt: self.session_system_prompt(system_prompt),
            harness_working_dir: harness_working_dir.to_path_buf(),
            resume_record: resume_record.cloned(),
            resume_requested,
            conversation_id,
            model_config: third_party_harness_model_id.map(str::to_owned),
            task_id,
            terminal_driver,
            attachments: Arc::new(attachments),
            mcp_servers: resolved_mcp_servers
                .configs
                .iter()
                .filter(|_| self.harness != Harness::Pi)
                .map(|(name, server)| mcp_server_for_acp(name, server))
                .collect(),
            known_mcp_servers: KnownMcpServers::from_resolved(resolved_mcp_servers),
            agent: Mutex::new(None),
            turn_state: Arc::default(),
        }))
    }
}

/// The protocol session with the agent running in the terminal.
struct RunningAgent {
    connection: Arc<AcpConnection>,
    session_id: Option<String>,
}

/// Why the handshake produced no session.
enum HandshakeError {
    /// The agent, or the connection to it, failed a handshake request.
    Protocol(anyhow::Error),
    /// The phase named here outran the handshake budget.
    TimedOut(&'static str),
}

impl From<anyhow::Error> for HandshakeError {
    fn from(error: anyhow::Error) -> Self {
        Self::Protocol(error)
    }
}

pub(crate) struct AcpHarnessRunner {
    harness: Harness,
    launch: AcpLaunchSpec,
    /// Names the bridge may launch `launch.program` under, preferred first.
    program_candidates: Vec<String>,
    /// The prompt as the user wrote it, echoed into the conversation.
    user_prompt: String,
    /// The full text sent to the agent, including server-composed context.
    prompt_text: String,
    /// `prompt_text` for a session that has the system prompt from elsewhere.
    prompt_text_without_system_prompt: String,
    /// The system prompt to send on the request that opens the session, to an agent that takes
    /// one there.
    session_system_prompt: Option<String>,
    harness_working_dir: PathBuf,
    /// The CLI session this run continues, when it is a follow-up to an earlier ACP run.
    resume_record: Option<crate::persistence::HarnessSessionRecord>,
    /// Whether the run was asked to continue a conversation, even when no record was found.
    resume_requested: bool,
    /// The conversation the run renders into. A run with no recorded session still binds to it
    /// rather than starting a new one.
    conversation_id: Option<ai_types::AIConversationId>,
    model_config: Option<String>,
    task_id: Option<AmbientAgentTaskId>,
    terminal_driver: ModelHandle<TerminalDriver>,
    attachments: Arc<AttachmentResolver>,
    mcp_servers: Vec<McpServer>,
    /// Every MCP server configured for the run, including ones the harness is given through
    /// its own config files rather than `session/new`.
    known_mcp_servers: KnownMcpServers,
    agent: Mutex<Option<RunningAgent>>,
    /// Turn activity reported by the turn driver.
    turn_state: Arc<TurnState>,
}

impl AcpHarnessRunner {
    fn setup_failed(&self, reason: String) -> AgentDriverError {
        AgentDriverError::HarnessSetupFailed {
            harness: self.harness.to_string(),
            reason,
        }
    }

    /// The run's error for a handshake that produced no session.
    fn handshake_failed(&self, error: HandshakeError) -> AgentDriverError {
        match error {
            HandshakeError::Protocol(error) => {
                // Code -32000 is the agent refusing the session for lack of credentials, which
                // is the run's configuration rather than a defect worth paging on.
                if let Some(rpc_error) = error
                    .downcast_ref::<RpcError>()
                    .filter(|error| error.code == -32000)
                {
                    return AgentDriverError::HarnessAuthCheckFailed {
                        harness: self.harness.to_string(),
                        detail: rpc_error.detail(),
                    };
                }
                let reason = format!("{error:#}");
                report_error!(
                    error.context("ACP handshake failed"),
                    extra: { "harness" => %self.harness }
                );
                self.setup_failed(reason)
            }
            HandshakeError::TimedOut(phase) => self.setup_failed(format!(
                "the agent did not finish {phase} within {HANDSHAKE_TIMEOUT:?}"
            )),
        }
    }

    fn running_agent(&self) -> Option<(Arc<AcpConnection>, Option<String>)> {
        self.agent
            .lock()
            .as_ref()
            .map(|agent| (agent.connection.clone(), agent.session_id.clone()))
    }

    /// Interrupts whatever the terminal session is running, which is the agent's block while
    /// the harness is up.
    async fn interrupt_terminal(&self, foreground: &ModelSpawner<AgentDriver>) {
        let terminal_driver = self.terminal_driver.clone();
        let _ = foreground
            .spawn(move |_, ctx| {
                terminal_driver.update(ctx, |driver, ctx| driver.send_interrupt_to_pty(ctx));
            })
            .await;
    }
}

#[cfg_attr(not(target_family = "wasm"), async_trait)]
#[cfg_attr(target_family = "wasm", async_trait(?Send))]
impl HarnessRunner for AcpHarnessRunner {
    fn harness_name(&self) -> &str {
        &self.launch.program
    }

    async fn start(
        &self,
        foreground: &ModelSpawner<AgentDriver>,
    ) -> Result<CommandHandle, AgentDriverError> {
        let (background, shell_family): (Arc<Background>, ShellFamily) = foreground
            .spawn(|me, ctx| {
                let shell_family = me
                    .terminal_driver
                    .as_ref(ctx)
                    .active_session_shell_type(ctx)
                    .map(ShellFamily::from)
                    .unwrap_or(ShellFamily::Posix);
                (ctx.background_executor(), shell_family)
            })
            .await
            .map_err(|_| AgentDriverError::InvalidRuntimeState)?;

        let programs = self
            .program_candidates
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let listener = BridgeListener::bind(&programs, &self.launch.args)
            .map_err(|error| self.setup_failed(format!("{error:#}")))?;
        let command = bridge_command(listener.launch_file(), shell_family)
            .map_err(|error| self.setup_failed(format!("{error:#}")))?;
        let terminal_driver = self.terminal_driver.clone();
        // A runner bound to a conversation is hosted by that conversation's pane. Its bridge
        // command must not be treated as a user command in the terminal: the conversation's
        // input keeps the keyboard while the session runs. A CLI-only run has no conversation
        // and keeps the ordinary terminal-command behaviour.
        let hosts_conversation = self.conversation_id.is_some();
        let command_handle = foreground
            .spawn(move |_, ctx| {
                terminal_driver.update(ctx, |driver, ctx| {
                    driver.execute_command_with_role(&command, hosts_conversation, ctx)
                })
            })
            .await??
            .await?;

        let clock = PhaseClock::start("connecting and initializing");
        let (reader, writer) = match listener.accept(HANDSHAKE_TIMEOUT).await {
            Ok(halves) => halves,
            Err(error) => {
                self.interrupt_terminal(foreground).await;
                return Err(self.setup_failed(format!("{error:#}")));
            }
        };
        drop(listener);
        let (question_tx, question_rx) = async_channel::unbounded::<CommandQuestion>();
        let request_context = Arc::new(AgentRequestContext {
            foreground: foreground.clone(),
            terminal_driver: self.terminal_driver.clone(),
            escape_char: shell_family.escape_char(),
            harness: self.harness,
            questions: question_tx,
        });
        let (connection, notifications) = AcpConnection::new(
            reader,
            writer,
            agent_request_handler(request_context),
            &background,
        );
        let connection = Arc::new(connection);
        *self.agent.lock() = Some(RunningAgent {
            connection: connection.clone(),
            session_id: None,
        });

        let handshake_connection = connection.clone();
        let handshake_clock = clock.clone();
        let handshake = async move {
            let connection = handshake_connection;
            let clock = handshake_clock;
            let initialize: InitializeResponse = connection
                .request(
                    protocol::METHOD_INITIALIZE,
                    InitializeParams {
                        protocol_version: PROTOCOL_VERSION,
                        client_capabilities: ClientCapabilities {
                            fs: FsCapabilities {
                                read_text_file: true,
                                write_text_file: true,
                            },
                            terminal: false,
                        },
                        client_info: ClientInfo {
                            name: "warp".to_owned(),
                            title: "Warp".to_owned(),
                            version: ChannelState::app_version()
                                .unwrap_or(env!("CARGO_PKG_VERSION"))
                                .to_owned(),
                        },
                    },
                )
                .await
                .context("initialize failed")?;
            let agent_description = initialize
                .agent_info
                .as_ref()
                .map(|info| format!("{} {}", info.name, info.version))
                .unwrap_or_else(|| "unknown".to_owned());
            // The agent answers with the highest version it supports that is no newer than
            // ours; anything else means the two sides would not agree on the wire format.
            if initialize.protocol_version != PROTOCOL_VERSION {
                return Err(anyhow!(
                    "agent {agent_description} speaks ACP protocol v{} but this client requires v{PROTOCOL_VERSION}",
                    initialize.protocol_version
                )
                .into());
            }
            let capabilities = &initialize.agent_capabilities;
            let extra_capabilities = capabilities.extra.keys().cloned().collect::<Vec<_>>();
            let steering_supported = initialize.supports_steering();
            log::info!(
                "ACP agent initialized: protocol v{} agent={agent_description} auth_methods={} \
                 load_session={} resume_session={} session_system_prompt={} \
                 prompt_capabilities={:?} steering={steering_supported} \
                 other_capabilities={extra_capabilities:?}",
                initialize.protocol_version,
                initialize.auth_methods.len(),
                capabilities.load_session,
                capabilities.session_capabilities.supports_resume(),
                capabilities.session_capabilities.supports_system_prompt(),
                capabilities.prompt_capabilities,
            );
            self.attachments
                .set_prompt_capabilities(capabilities.prompt_capabilities);
            let session_meta = session_meta_for_system_prompt(
                self.session_system_prompt.as_deref(),
                &capabilities.session_capabilities,
            );
            let system_prompt_sent_with_session = session_meta.is_some();
            clock.restart("opening its session");
            let plan = plan_session(
                self.resume_record.as_ref(),
                self.resume_requested,
                self.harness,
                &self.harness_working_dir,
                capabilities,
            );
            let (mut session, origin) = open_session(
                &connection,
                plan,
                self.harness_working_dir.display().to_string(),
                self.mcp_servers.clone(),
                session_meta,
                &clock,
            )
            .await?;
            configure_model_and_thinking_through_acp(
                &connection,
                &mut session,
                self.model_config.as_deref(),
            )
            .await?;
            let suppressed_startup_message = match self.harness {
                Harness::Pi => pi::startup_message(&session.meta),
                Harness::Claude
                | Harness::Codex
                | Harness::Gemini
                | Harness::Oz
                | Harness::OpenCode
                | Harness::Unknown => None,
            };
            Ok::<_, HandshakeError>((
                session.session_id,
                suppressed_startup_message,
                origin,
                steering_supported,
                system_prompt_sent_with_session,
            ))
        }
        .fuse();
        pin_mut!(handshake);
        // Each phase gets the full budget; a timed-out `session/resume` or `session/load` cannot
        // be taken back, so it ends the run rather than falling back to a new session on the same
        // connection.
        let deadline = clock.expire(HANDSHAKE_TIMEOUT).fuse();
        pin_mut!(deadline);
        let session_id = select! {
            result = handshake => result,
            _ = deadline => Err(HandshakeError::TimedOut(clock.phase())),
        };
        let (
            session_id,
            suppressed_startup_message,
            origin,
            steering_supported,
            system_prompt_sent_with_session,
        ) = match session_id {
            Ok(session) => session,
            Err(error) => {
                connection.close().await;
                self.interrupt_terminal(foreground).await;
                return Err(self.handshake_failed(error));
            }
        };
        match &origin {
            SessionOrigin::New => log::info!("ACP session {session_id} created"),
            SessionOrigin::Resumed(ReopenMethod::Resume) => {
                log::info!("ACP session {session_id} resumed")
            }
            SessionOrigin::Resumed(ReopenMethod::Load) => log::info!(
                "ACP session {session_id} loaded; the history the agent replayed was discarded"
            ),
            SessionOrigin::ResumeMissed(miss) => log::warn!(
                "Could not reopen the restored conversation's ACP session ({miss}); continuing \
                 in new session {session_id} without its earlier turns"
            ),
        }
        if let Some(agent) = self.agent.lock().as_mut() {
            agent.session_id = Some(session_id.clone());
        }

        let run_id = self.task_id.map(|id| id.to_string());
        let host = Arc::new(DriverTurnHost {
            foreground: foreground.clone(),
            terminal_driver: self.terminal_driver.clone(),
            escape_char: shell_family.escape_char(),
            run_id,
            resume_conversation_id: self
                .resume_record
                .as_ref()
                .map(|record| record.conversation_id)
                .or(self.conversation_id),
        });
        let turn = match host.begin_turn().await {
            Ok(turn) => turn,
            Err(error) => {
                connection.close().await;
                self.interrupt_terminal(foreground).await;
                return Err(AgentDriverError::HarnessSetupFailed {
                    harness: "acp".to_owned(),
                    reason: format!("{error:#}"),
                });
            }
        };
        // The CLI session is now bound to the conversation; remember its id so a follow-up after
        // this process ends can reopen it instead of starting over. The exchange this run just
        // opened counts as seen once the run is over, so the next run is handed only what came
        // after it.
        let conversation_id = turn.conversation_id;
        let last_seen_exchange_count =
            with_ai_controller(foreground, &self.terminal_driver, move |_, ctx| {
                crate::ai::blocklist::BlocklistAIHistoryModel::as_ref(ctx)
                    .conversation(&conversation_id)
                    .map_or(0, |conversation| conversation.exchange_count())
            })
            .await
            .unwrap_or(0);
        record_harness_session(
            foreground,
            crate::persistence::HarnessSessionRecord {
                conversation_id: turn.conversation_id,
                harness: self.harness,
                session_id: session_id.clone(),
                working_directory: self.harness_working_dir.clone(),
                last_seen_exchange_count,
            },
        )
        .await;

        let (follow_up_tx, follow_up_rx) = async_channel::unbounded::<ExternalHarnessPrompt>();
        let (cancel_tx, cancel_rx) = async_channel::unbounded::<ExternalHarnessCancel>();
        with_ai_controller(foreground, &self.terminal_driver, move |controller, _| {
            controller.set_external_harness_prompt_sink(follow_up_tx);
            controller.set_external_harness_cancel_sink(cancel_tx);
        })
        .await?;

        let needs_create_task = turn.needs_create_task;
        let mapper_task_id = if needs_create_task {
            // A fresh conversation's optimistic root task takes this id when upgraded.
            Uuid::new_v4().to_string()
        } else {
            // ZapNG's own agent already upgraded the root task; the harness's messages belong
            // to that task and a `CreateTask` for it would replace the conversation.
            turn.root_task_id.clone()
        };
        let prompt_text = if system_prompt_belongs_in_turn(&origin, system_prompt_sent_with_session)
        {
            self.prompt_text.clone()
        } else {
            self.prompt_text_without_system_prompt.clone()
        };
        let mut mapper = AcpTurnMapper::new(
            mapper_task_id,
            turn.request_id.clone(),
            self.known_mcp_servers.clone(),
        );
        let mut initial_actions = Vec::new();
        if let SessionOrigin::ResumeMissed(miss) = &origin {
            initial_actions.push(mapper.notice_action(&resume_missed_notice(miss)));
        }
        initial_actions.extend(mapper.initial_actions(&self.user_prompt, needs_create_task));
        apply_actions(
            foreground,
            &self.terminal_driver,
            &turn.stream_id,
            initial_actions,
        )
        .await?;

        let turn_driver = TurnDriver {
            connection,
            notifications,
            follow_ups: Some(follow_up_rx),
            cancels: Some(cancel_rx),
            questions: Some(question_rx),
            host,
            state: self.turn_state.clone(),
            harness: self.harness,
            turn,
            session_id,
            suppressed_startup_message,
            prompt_text,
            attachments: self.attachments.clone(),
            queued: std::collections::VecDeque::new(),
            cancel_deadline: STEER_CANCEL_DEADLINE,
            steer_settle_deadline: STEER_SETTLE_DEADLINE,
            timer_factory: Arc::new(cancel_deadline),
            steering_supported,
            steering: None,
            awaiting_steer: VecDeque::new(),
            late_steers: Mutex::new(FuturesUnordered::new()),
        };
        background
            .spawn(async move { turn_driver.run(&mut mapper).await })
            .detach();

        // The agent's block is the command the driver waits on. The driver decides when the run
        // is over (from the native conversation's status and its idle windows) and ends it
        // through `exit`; the turn driver just keeps the session serviceable until then.
        Ok(command_handle)
    }

    async fn save_conversation(
        &self,
        _save_point: SavePoint,
        _foreground: &ModelSpawner<AgentDriver>,
    ) -> Result<()> {
        // The native conversation is streamed live to viewers; there is no separate transcript
        // to persist for an ACP run in this tree.
        Ok(())
    }

    /// Cancels any turn in flight and waits up to [`EXIT_CANCEL_DEADLINE`] for the agent to
    /// answer it before closing the connection, so an agent that persists its session at the end
    /// of a turn gets to. The driver's exit ladder only starts once this returns.
    async fn exit(&self, _foreground: &ModelSpawner<AgentDriver>) -> Result<()> {
        let Some((connection, session_id)) = self.running_agent() else {
            return Ok(());
        };
        if let Some(session_id) = session_id {
            connection
                .notify(
                    protocol::METHOD_SESSION_CANCEL,
                    CancelParams {
                        session_id: session_id.clone(),
                    },
                )
                .await?;
            connection
                .cancel_pending_permission_requests(&session_id)
                .await;
            let idle = self.turn_state.wait_until_idle().fuse();
            pin_mut!(idle);
            select! {
                _ = idle => {}
                _ = Timer::after(EXIT_CANCEL_DEADLINE).fuse() => log::warn!(
                    "ACP agent did not answer session/cancel within {EXIT_CANCEL_DEADLINE:?} \
                     on exit; closing anyway"
                ),
            }
        }
        connection.close().await;
        Ok(())
    }

    fn is_settling_turn(&self) -> bool {
        self.turn_state.is_settling()
    }

    /// Interrupts the agent's block; the driver's exit ladder force-kills the process group if
    /// that is not enough.
    async fn exit_followup(&self, foreground: &ModelSpawner<AgentDriver>) -> Result<()> {
        if self.running_agent().is_some() {
            self.interrupt_terminal(foreground).await;
        }
        Ok(())
    }

    async fn cleanup(&self, _foreground: &ModelSpawner<AgentDriver>) -> Result<()> {
        self.agent.lock().take();
        Ok(())
    }
}

/// The visible notice shown in the conversation when a continued run could not reopen the
/// earlier agent session. A resume miss never fails the run, so this is how the user learns why
/// the agent does not remember the earlier turns.
pub(in crate::ai::agent_sdk::driver::harness::acp) fn resume_missed_notice(
    miss: &ResumeMiss,
) -> String {
    let reason = match miss {
        ResumeMiss::NoRecord => crate::t!("acp-harness-resume-missed-no-record"),
        ResumeMiss::StaleRecord => crate::t!("acp-harness-resume-missed-stale-record"),
        ResumeMiss::AgentCannotReopen => crate::t!("acp-harness-resume-missed-not-supported"),
        ResumeMiss::Rejected { method, error } => {
            let method = method.to_string();
            crate::t!(
                "acp-harness-resume-missed-refused",
                method = method.as_str(),
                error = error.as_str()
            )
        }
    };
    crate::t!("acp-harness-resume-missed", reason = reason.as_str())
}

/// Sends the conversation's CLI session id to the persistence writer, which owns the database.
async fn record_harness_session(
    foreground: &ModelSpawner<AgentDriver>,
    record: crate::persistence::HarnessSessionRecord,
) {
    use crate::persistence::{ModelEvent, PersistenceWriter};

    let conversation_id = record.conversation_id;
    let harness = record.harness;
    let queued = foreground
        .spawn(move |_, ctx| {
            let Some(sender) = PersistenceWriter::as_ref(ctx).sender() else {
                return false;
            };
            sender
                .send(ModelEvent::UpsertHarnessSession { record })
                .is_ok()
        })
        .await;
    match queued {
        Ok(true) => log::info!("Recorded the ACP session for conversation {conversation_id}"),
        _ => log::warn!(
            "Could not record the ACP session for conversation {conversation_id} ({harness})"
        ),
    }
}

/// Runs `f` against the driver terminal's AI controller on the foreground thread, which owns
/// every entity involved. The terminal view handle is cloned only for the synchronous callback
/// (the borrow of `ctx` through the driver must end before the view can be updated) and is
/// released when it returns.
async fn with_ai_controller<T: Send + 'static>(
    foreground: &ModelSpawner<AgentDriver>,
    terminal_driver: &ModelHandle<TerminalDriver>,
    f: impl FnOnce(&mut BlocklistAIController, &mut ModelContext<BlocklistAIController>) -> T
    + Send
    + 'static,
) -> Result<T, AgentDriverError> {
    let terminal_driver = terminal_driver.clone();
    foreground
        .spawn(move |_, ctx| {
            let terminal = terminal_driver.as_ref(ctx).terminal_view().clone();
            terminal.update(ctx, |terminal, ctx| terminal.ai_controller().update(ctx, f))
        })
        .await
        .map_err(|_| AgentDriverError::InvalidRuntimeState)
}

/// The turn driver's view of the driver: the bound native conversation, reached on the
/// foreground thread, and the terminal the agent runs in.
struct DriverTurnHost {
    foreground: ModelSpawner<AgentDriver>,
    terminal_driver: ModelHandle<TerminalDriver>,
    escape_char: EscapeChar,
    run_id: Option<String>,
    /// The conversation a continued run renders into and reopens.
    resume_conversation_id: Option<ai_types::AIConversationId>,
}

#[async_trait]
impl TurnHost for DriverTurnHost {
    async fn begin_turn(&self) -> Result<ExternalHarnessTurn> {
        let run_id = self.run_id.clone();
        let resume_conversation_id = self.resume_conversation_id;
        with_ai_controller(
            &self.foreground,
            &self.terminal_driver,
            move |controller, ctx| {
                let conversation_id =
                    controller
                        .native_prompt_conversation_id()
                        .unwrap_or_else(|| {
                            controller.bind_native_prompt_conversation(resume_conversation_id, ctx)
                        });
                controller.begin_external_harness_turn(conversation_id, run_id, ctx)
            },
        )
        .await
        .map_err(|error| anyhow!("{error}"))?
        .map_err(|error| anyhow!("could not open conversation turn: {error}"))
    }

    async fn apply_actions(
        &self,
        stream_id: &ResponseStreamId,
        actions: Vec<ClientAction>,
    ) -> Result<()> {
        apply_actions(&self.foreground, &self.terminal_driver, stream_id, actions)
            .await
            .map_err(|error| anyhow!("{error}"))
    }

    async fn finish_turn(
        &self,
        stream_id: ResponseStreamId,
        finished: StreamFinished,
    ) -> Result<()> {
        apply_event(
            &self.foreground,
            &self.terminal_driver,
            stream_id,
            response_event::Type::Finished(finished),
        )
        .await
        .map_err(|error| anyhow!("{error}"))
    }

    async fn cancel_turn(&self, stream_id: ResponseStreamId, by: TurnCancellation) {
        let reason = match by {
            TurnCancellation::FollowUp => CancellationReason::FollowUpSubmitted {
                is_for_same_conversation: true,
            },
            TurnCancellation::Interrupt => CancellationReason::ManuallyCancelled,
        };
        let cancelled = with_ai_controller(
            &self.foreground,
            &self.terminal_driver,
            move |controller, ctx| {
                controller.cancel_external_harness_turn(&stream_id, reason, ctx);
            },
        )
        .await;
        if cancelled.is_err() {
            log::warn!("Agent driver dropped before the cancelled ACP turn could be finished");
        }
    }

    async fn ask_about_command(
        &self,
        conversation_id: AIConversationId,
        task_id: String,
        tool_call_id: String,
        command: String,
    ) -> Result<ExternalCommandQuestion> {
        let escape_char = self.escape_char;
        with_ai_controller(
            &self.foreground,
            &self.terminal_driver,
            move |controller, ctx| {
                controller.ask_about_external_command(
                    conversation_id,
                    task_id,
                    tool_call_id,
                    command,
                    escape_char,
                    ctx,
                )
            },
        )
        .await
        .map_err(|error| anyhow!("{error}"))
    }

    async fn mark_conversation_cancelled(&self) {
        let marked = with_ai_controller(
            &self.foreground,
            &self.terminal_driver,
            move |controller, ctx| {
                if let Some(conversation_id) = controller.native_prompt_conversation_id() {
                    controller.mark_external_harness_conversation_cancelled(conversation_id, ctx);
                }
            },
        )
        .await;
        if marked.is_err() {
            log::warn!(
                "Agent driver dropped before the ACP conversation could be marked cancelled"
            );
        }
    }

    async fn interrupt_terminal(&self) {
        let terminal_driver = self.terminal_driver.clone();
        let _ = self
            .foreground
            .spawn(move |_, ctx| {
                terminal_driver.update(ctx, |driver, ctx| driver.send_interrupt_to_pty(ctx));
            })
            .await;
    }

    async fn turn_driver_stopped(&self) {
        let _ = with_ai_controller(&self.foreground, &self.terminal_driver, |controller, _| {
            controller.release_external_harness_sinks();
        })
        .await;
    }
}

async fn apply_actions(
    foreground: &ModelSpawner<AgentDriver>,
    terminal_driver: &ModelHandle<TerminalDriver>,
    stream_id: &ResponseStreamId,
    actions: Vec<ClientAction>,
) -> Result<(), AgentDriverError> {
    if actions.is_empty() {
        return Ok(());
    }
    apply_event(
        foreground,
        terminal_driver,
        stream_id.clone(),
        response_event::Type::ClientActions(response_event::ClientActions { actions }),
    )
    .await
}

async fn apply_event(
    foreground: &ModelSpawner<AgentDriver>,
    terminal_driver: &ModelHandle<TerminalDriver>,
    stream_id: ResponseStreamId,
    event: response_event::Type,
) -> Result<(), AgentDriverError> {
    with_ai_controller(foreground, terminal_driver, move |controller, ctx| {
        controller.apply_external_harness_event(
            &stream_id,
            ResponseEvent {
                r#type: Some(event),
            },
            ctx,
        );
    })
    .await
}

/// What answering the agent's requests needs from the driver: a way onto the foreground thread
/// to consult the permission model, the shell whose quoting rules the policy parses commands
/// with, and the way to the turn driver for what the user has to decide.
struct AgentRequestContext {
    foreground: ModelSpawner<AgentDriver>,
    terminal_driver: ModelHandle<TerminalDriver>,
    escape_char: EscapeChar,
    harness: Harness,
    questions: async_channel::Sender<CommandQuestion>,
}

impl AgentRequestContext {
    /// Has the turn driver ask the user about `command`, which `call` is to run. `None` when the
    /// question was taken back unanswered.
    async fn ask(&self, call: ToolCallFields, command: String) -> Option<bool> {
        let (reply, answer) = oneshot::channel();
        self.questions
            .send(CommandQuestion {
                call,
                command,
                reply,
            })
            .await
            .ok()?;
        answer.await.ok()
    }

    async fn evaluate(&self, request: PolicyRequest) -> Result<PolicyDecision, RpcError> {
        let terminal_driver = self.terminal_driver.clone();
        let escape_char = self.escape_char;
        self.foreground
            .spawn(move |_, ctx| {
                let terminal = terminal_driver.as_ref(ctx).terminal_view().clone();
                let controller = terminal.as_ref(ctx).ai_controller().clone();
                request.evaluate(controller.as_ref(ctx), terminal.id(), escape_char, ctx)
            })
            .await
            .map_err(|_| RpcError::internal("the agent driver is no longer running"))
    }
}

/// Answers the requests an ACP agent may make of its client. Runs on the connection's read
/// loop (a background runtime thread), so file system work is moved to blocking threads to keep
/// protocol reads flowing.
fn agent_request_handler(context: Arc<AgentRequestContext>) -> connection::AgentRequestHandler {
    Arc::new(move |method, params| {
        let context = context.clone();
        match method {
            protocol::METHOD_REQUEST_PERMISSION => {
                async move { answer_permission_request(&context, params).await }.boxed()
            }
            protocol::METHOD_FS_READ_TEXT_FILE => blocking(move || read_text_file(params)).boxed(),
            protocol::METHOD_FS_WRITE_TEXT_FILE => {
                async move { write_text_file(&context, params).await }.boxed()
            }
            other => future::ready(Err(RpcError::method_not_found(other))).boxed(),
        }
    })
}

async fn blocking(
    work: impl FnOnce() -> Result<Value, RpcError> + Send + 'static,
) -> Result<Value, RpcError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(RpcError::internal)?
}

/// How a permission request is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PermissionAnswer {
    /// Nothing the user decides stands against it: the broadest "allow" option.
    Allowed,
    /// The user approved it: the narrowest "allow" option. What the user wants to be remembered
    /// is ZapNG's to keep, since the agent would no longer ask about what it remembers itself.
    Approved,
    /// The policy or the user refused it: the narrowest "reject" option.
    Refused,
    /// Nobody decides on it any more.
    Cancelled,
}

/// Answers the request as Warp's permission policy decides (see [`policy`]), asking the user
/// where it says so.
async fn answer_permission_request(
    context: &AgentRequestContext,
    params: Value,
) -> Result<Value, RpcError> {
    let mut params: RequestPermissionParams =
        serde_json::from_value(params).map_err(RpcError::internal)?;
    if context.harness == Harness::Codex {
        unwrap_codex_shell(&mut params.tool_call);
    }
    let decision = match PolicyRequest::for_tool_call(&params.tool_call) {
        Some(request) => context.evaluate(request).await?,
        None => PolicyDecision::Allow,
    };
    // Titles and option names are the agent's own words and can quote commands or paths, so the
    // log carries neither.
    let answer = match decision {
        PolicyDecision::Allow => {
            log::info!("Allowing an ACP permission request");
            PermissionAnswer::Allowed
        }
        PolicyDecision::Deny { reason } => {
            log::warn!("Refusing an ACP permission request: {reason}");
            PermissionAnswer::Refused
        }
        PolicyDecision::Ask { command } => {
            log::info!("Asking the user about an ACP permission request");
            let answer = match context.ask(params.tool_call, command).await {
                Some(true) => PermissionAnswer::Approved,
                Some(false) => PermissionAnswer::Refused,
                None => PermissionAnswer::Cancelled,
            };
            log::info!("The user's decision on an ACP permission request: {answer:?}");
            answer
        }
    };
    let outcome = permission_outcome(answer, &params.options);
    serde_json::to_value(RequestPermissionResponse { outcome }).map_err(RpcError::internal)
}

fn permission_outcome(answer: PermissionAnswer, options: &[PermissionOption]) -> PermissionOutcome {
    let preferred_kinds: &[PermissionOptionKind] = match answer {
        PermissionAnswer::Allowed => &[
            PermissionOptionKind::AllowAlways,
            PermissionOptionKind::AllowOnce,
        ],
        PermissionAnswer::Approved => &[
            PermissionOptionKind::AllowOnce,
            PermissionOptionKind::AllowAlways,
        ],
        PermissionAnswer::Refused => &[
            PermissionOptionKind::RejectOnce,
            PermissionOptionKind::RejectAlways,
        ],
        PermissionAnswer::Cancelled => &[],
    };
    let chosen = preferred_kinds
        .iter()
        .find_map(|kind| options.iter().find(|option| option.kind == *kind));
    let chosen = match answer {
        // Agents that offer no allow option are answered with whatever they did offer; anything
        // else would wedge the run.
        PermissionAnswer::Allowed | PermissionAnswer::Approved => {
            chosen.or_else(|| options.first())
        }
        PermissionAnswer::Refused | PermissionAnswer::Cancelled => chosen,
    };
    match chosen {
        Some(option) => PermissionOutcome::Selected {
            option_id: option.option_id.clone(),
        },
        None => PermissionOutcome::Cancelled,
    }
}

fn read_text_file(params: Value) -> Result<Value, RpcError> {
    let params: ReadTextFileParams = serde_json::from_value(params).map_err(RpcError::internal)?;
    let content = std::fs::read_to_string(&params.path)
        .with_context(|| format!("reading {}", params.path))
        .map_err(RpcError::internal)?;
    let content = match (params.line, params.limit) {
        (None, None) => content,
        (line, limit) => {
            let start = line.unwrap_or(1).saturating_sub(1) as usize;
            let lines = content.lines().skip(start);
            match limit {
                Some(limit) => lines.take(limit as usize).collect::<Vec<_>>().join("\n"),
                None => lines.collect::<Vec<_>>().join("\n"),
            }
        }
    };
    serde_json::to_value(ReadTextFileResponse { content }).map_err(RpcError::internal)
}

async fn write_text_file(context: &AgentRequestContext, params: Value) -> Result<Value, RpcError> {
    let params: WriteTextFileParams = serde_json::from_value(params).map_err(RpcError::internal)?;
    if let PolicyDecision::Deny { reason } =
        context.evaluate(PolicyRequest::write(&params.path)).await?
    {
        log::warn!("Refusing ACP fs/write_text_file: {reason}");
        return Err(RpcError::internal(format!(
            "writing {} is not permitted: {reason}",
            params.path
        )));
    }
    blocking(move || {
        if let Some(parent) = Path::new(&params.path).parent() {
            std::fs::create_dir_all(parent).map_err(RpcError::internal)?;
        }
        std::fs::write(&params.path, params.content)
            .with_context(|| format!("writing {}", params.path))
            .map_err(RpcError::internal)?;
        Ok(Value::Null)
    })
    .await
}

/// The extension data that carries `system_prompt` on the request that opens a session, which
/// only an agent that announced it takes a system prompt there is sent.
fn session_meta_for_system_prompt(
    system_prompt: Option<&str>,
    capabilities: &SessionCapabilities,
) -> Option<SessionRequestMeta> {
    system_prompt
        .filter(|_| capabilities.supports_system_prompt())
        .map(|system_prompt| SessionRequestMeta::claude_system_prompt(system_prompt.to_owned()))
}

/// Whether the opening turn of a session opened as `origin` carries the system prompt. It does
/// not when the request that opened the session did. Nor does it in a reopened session, whose
/// transcript holds the system prompt from its first turn: sending it in another turn would
/// add it to that transcript again.
fn system_prompt_belongs_in_turn(origin: &SessionOrigin, sent_with_session: bool) -> bool {
    match origin {
        SessionOrigin::Resumed(ReopenMethod::Resume | ReopenMethod::Load) => false,
        SessionOrigin::New | SessionOrigin::ResumeMissed(_) => !sent_with_session,
    }
}
fn mcp_server_for_acp(name: &str, server: &JSONMCPServer) -> McpServer {
    match &server.transport_type {
        JSONTransportType::CLIServer {
            command, args, env, ..
        } => McpServer::Stdio {
            name: name.to_owned(),
            command: command.clone(),
            args: args.clone(),
            env: env
                .iter()
                .map(|(name, value)| protocol::EnvVariable {
                    name: name.clone(),
                    value: value.clone(),
                })
                .collect(),
        },
        JSONTransportType::SSEServer { url, headers } => McpServer::Remote {
            kind: "http",
            name: name.to_owned(),
            url: url.clone(),
            headers: headers
                .iter()
                .map(|(name, value)| protocol::HttpHeader {
                    name: name.clone(),
                    value: value.clone(),
                })
                .collect(),
        },
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
