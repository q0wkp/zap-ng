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
//! so this transport is local-only. The agent reads and writes files itself: the client offers
//! none of the `fs/*` methods, and answers a request for one as it does any unknown method.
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
mod question;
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
use futures::stream::FuturesUnordered;
use futures::{FutureExt, future, pin_mut, select};
use parking_lot::Mutex;
use secret_redaction::redact_secrets_and_keys;
use serde_json::Value;
use uuid::Uuid;
use warp_cli::agent::{Harness, HarnessTransport};
use warp_core::channel::ChannelState;
use warp_errors::report_error;
use warp_managed_secrets::ManagedSecretValue;
use warp_multi_agent_api::response_event::StreamFinished;
use warp_multi_agent_api::{ClientAction, Message, ResponseEvent, response_event};
use warp_util::path::{EscapeChar, ShellFamily};
use warpui::r#async::Timer;
use warpui::r#async::executor::Background;
use warpui::{AppContext, EntityId, ModelContext, ModelHandle, ModelSpawner, SingletonEntity};

use self::attachments::AttachmentResolver;
use self::bridge::{BridgeListener, bridge_command};
use self::connection::{AcpConnection, AnswerWritten, RpcError};
use self::launch::AcpLaunchSpec;
use self::manifest::HarnessManifest;
use self::mapping::{AcpTurnMapper, unwrap_codex_shell};
use self::mcp_projection::KnownMcpServers;
use self::model_config::configure_model_and_thinking_through_acp;
use self::protocol::{
    CancelParams, ClientCapabilities, ClientInfo, FsCapabilities, InitializeParams,
    InitializeResponse, McpServer, PROTOCOL_VERSION, RequestPermissionParams,
    RequestPermissionResponse, SessionCapabilities, SessionRequestMeta, ToolCallFields,
};
use self::resume::{
    PhaseClock, ReopenMethod, ResumeMiss, SessionOrigin, open_session, plan_session,
};
use self::turn_driver::{
    EXIT_CANCEL_DEADLINE, PermissionQuestion, STEER_CANCEL_DEADLINE, STEER_SETTLE_DEADLINE,
    TurnCancellation, TurnDriver, TurnHost, TurnState, UnwrittenAnswers, cancel_deadline,
};
use super::super::terminal::{CommandHandle, TerminalDriver};
use super::super::{AgentDriver, AgentDriverError};
use super::antigravity::prepare_antigravity_environment_config;
use super::claude_code::{
    default_claude_sessions_to_manual_permission_mode, prepare_claude_environment_config,
};
use super::codex::prepare_codex_environment_config;
use super::gemini::prepare_gemini_environment_config;
use super::pi::prepare_pi_environment_config;
use super::{
    AcpAdapter, HarnessRunner, JSONMCPServer, ResolvedMCPServers, SavePoint, ThirdPartyHarness,
    install_docs_url, pi, prepare_harness_failure_output, validate_cli_installed,
};
use crate::ai::agent::CancellationReason;
use crate::ai::blocklist::{
    BlocklistAIController, ExternalAnswer, ExternalEffect, ExternalHarnessCancel,
    ExternalHarnessPrompt, ExternalHarnessTurn, ExternalPermissionOption,
    ExternalPermissionRequest, ExternalPermissionVerdict, ExternalQuestion, ResponseStreamId,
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
            Harness::Codex | Harness::Gemini | Harness::Pi | Harness::Antigravity => None,
        };
        [resumption_prompt, system_prompt_in_turn, Some(prompt)]
            .into_iter()
            .flatten()
            .filter(|part| !part.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// The system prompt for the request that opens the session to carry. Claude and
    /// Antigravity receive it via `_meta`; the harness bootstrap places the other harnesses' in
    /// their own config.
    fn session_system_prompt(&self, system_prompt: Option<&str>) -> Option<String> {
        match self.harness {
            Harness::Claude | Harness::Antigravity => system_prompt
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
            Harness::Antigravity => prepare_antigravity_environment_config(
                &dirs::home_dir().context("could not determine home directory")?,
                resolved_env_vars,
            ),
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
            Harness::Antigravity => CLIAgent::Antigravity,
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

/// Sanitizes terminal output captured during an ACP handshake failure so diagnostics are bounded
/// and free of credentials. Redacting comes first: a key cut by the bound would no longer be
/// recognized.
fn sanitize_acp_terminal_output(terminal_output: Option<&str>) -> Option<String> {
    terminal_output
        .map(|output| {
            let mut output = output.to_owned();
            redact_secrets_and_keys(&mut output);
            prepare_harness_failure_output(&output)
        })
        .filter(|output| !output.is_empty())
}

/// Formats an ACP `-32000` authentication failure detail with an already-sanitized terminal
/// stderr excerpt so underlying provider/CLI auth errors remain diagnosable.
fn format_acp_auth_check_detail(mut rpc_detail: String, sanitized_output: Option<&str>) -> String {
    redact_secrets_and_keys(&mut rpc_detail);
    match sanitized_output {
        Some(excerpt) => format!("{rpc_detail}\n{excerpt}"),
        None => rpc_detail,
    }
}

impl AcpHarnessRunner {
    fn setup_failed(&self, reason: String) -> AgentDriverError {
        AgentDriverError::HarnessSetupFailed {
            harness: self.harness.to_string(),
            reason,
        }
    }

    /// The run's error for a handshake that produced no session.
    fn handshake_failed(
        &self,
        error: HandshakeError,
        terminal_output: Option<&str>,
    ) -> AgentDriverError {
        let sanitized_output = sanitize_acp_terminal_output(terminal_output);
        match error {
            HandshakeError::Protocol(error) => {
                // Code -32000 is the agent refusing the session for lack of credentials, which
                // is the run's configuration rather than a defect worth paging on.
                if let Some(rpc_error) = error
                    .downcast_ref::<RpcError>()
                    .filter(|error| error.code == -32000)
                {
                    let detail = format_acp_auth_check_detail(
                        rpc_error.detail(),
                        sanitized_output.as_deref(),
                    );
                    log::warn!(
                        "ACP handshake auth check failed for {}: {detail}",
                        self.harness
                    );
                    return AgentDriverError::HarnessAuthCheckFailed {
                        harness: self.harness.to_string(),
                        detail,
                    };
                }
                if let Some(excerpt) = sanitized_output.as_deref() {
                    log::warn!(
                        "ACP handshake failed for {}: stderr={excerpt}",
                        self.harness
                    );
                }
                let reason = format!("{error:#}");
                report_error!(
                    error.context("ACP handshake failed"),
                    extra: { "harness" => %self.harness }
                );
                self.setup_failed(reason)
            }
            HandshakeError::TimedOut(phase) => {
                if let Some(excerpt) = sanitized_output.as_deref() {
                    log::warn!(
                        "ACP handshake timed out for {} ({phase}): stderr={excerpt}",
                        self.harness
                    );
                }
                self.setup_failed(format!(
                    "the agent did not finish {phase} within {HANDSHAKE_TIMEOUT:?}"
                ))
            }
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
        let (question_tx, question_rx) = async_channel::unbounded::<PermissionQuestion>();
        let unwritten_answers = UnwrittenAnswers::default();
        let request_context = Arc::new(AgentRequestContext {
            foreground: foreground.clone(),
            terminal_driver: self.terminal_driver.clone(),
            escape_char: shell_family.escape_char(),
            harness: self.harness,
            questions: question_tx,
            unwritten_answers: unwritten_answers.clone(),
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
                                read_text_file: false,
                                write_text_file: false,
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
                self.harness,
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
                | Harness::Antigravity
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
                let block_id = command_handle.block_id().clone();
                let terminal_driver = self.terminal_driver.clone();
                let terminal_output = foreground
                    .spawn(move |_, ctx| {
                        terminal_driver
                            .as_ref(ctx)
                            .block_output_plaintext(&block_id, ctx)
                    })
                    .await
                    .ok()
                    .flatten();
                return Err(self.handshake_failed(error, terminal_output.as_deref()));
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
            unwritten_answers,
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

    async fn amend_tool_call(
        &self,
        conversation_id: AIConversationId,
        message: Message,
    ) -> Result<()> {
        with_ai_controller(
            &self.foreground,
            &self.terminal_driver,
            move |controller, ctx| {
                controller.amend_external_harness_tool_call(conversation_id, message, ctx);
            },
        )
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

    async fn ask_permission(
        &self,
        conversation_id: AIConversationId,
        task_id: String,
        tool_call_id: String,
        request: ExternalPermissionRequest,
    ) -> Result<ExternalQuestion> {
        let escape_char = self.escape_char;
        with_ai_controller(
            &self.foreground,
            &self.terminal_driver,
            move |controller, ctx| {
                controller.ask_external_permission(
                    conversation_id,
                    task_id,
                    tool_call_id,
                    request,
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
/// to consult the permission model, the shell whose quoting rules commands are parsed with, and the
/// way to the turn driver for what the user has to decide.
struct AgentRequestContext {
    foreground: ModelSpawner<AgentDriver>,
    terminal_driver: ModelHandle<TerminalDriver>,
    escape_char: EscapeChar,
    harness: Harness,
    questions: async_channel::Sender<PermissionQuestion>,
    /// Shared with the turn driver.
    unwritten_answers: UnwrittenAnswers,
}

impl AgentRequestContext {
    /// Has the turn driver put a request to the user. `None` when the question was taken back
    /// unanswered.
    async fn ask(
        &self,
        call: ToolCallFields,
        effect: ExternalEffect,
        options: Vec<ExternalPermissionOption>,
        written: AnswerWritten,
    ) -> Option<ExternalAnswer> {
        let (reply, answer) = self.unwritten_answers.reply(written);
        self.questions
            .send(PermissionQuestion {
                call,
                effect,
                options,
                reply,
            })
            .await
            .ok()?;
        answer.await.ok()
    }

    /// Reads off the driver's terminal, given its controller and its id.
    async fn consult<T: Send + 'static>(
        &self,
        read: impl FnOnce(&BlocklistAIController, EntityId, &AppContext) -> T + Send + 'static,
    ) -> Result<T, RpcError> {
        let terminal_driver = self.terminal_driver.clone();
        self.foreground
            .spawn(move |_, ctx| {
                let terminal = terminal_driver.as_ref(ctx).terminal_view().clone();
                let controller = terminal.as_ref(ctx).ai_controller().clone();
                read(controller.as_ref(ctx), terminal.id(), ctx)
            })
            .await
            .map_err(|_| RpcError::internal("the agent driver is no longer running"))
    }
}

/// Answers the requests an ACP agent may make of its client, of which a permission is the only
/// one. Runs on the connection's read loop (a background runtime thread).
fn agent_request_handler(context: Arc<AgentRequestContext>) -> connection::AgentRequestHandler {
    Arc::new(move |method, params, written| {
        let context = context.clone();
        match method {
            protocol::METHOD_REQUEST_PERMISSION => {
                async move { answer_permission_request(&context, params, written).await }.boxed()
            }
            other => future::ready(Err(RpcError::method_not_found(other))).boxed(),
        }
    })
}

/// Answers a permission request with what the user, or auto-approve in the user's place, chooses
/// among the agent's options (see [`policy`]).
async fn answer_permission_request(
    context: &AgentRequestContext,
    params: Value,
    written: AnswerWritten,
) -> Result<Value, RpcError> {
    let RequestPermissionParams {
        tool_call: mut call,
        options,
    } = serde_json::from_value(params).map_err(RpcError::internal)?;
    if context.harness == Harness::Codex {
        unwrap_codex_shell(&mut call);
    }
    let options = policy::options_of(options);
    // Titles and option names are the agent's own words and can quote commands or paths, so the
    // log carries neither.
    let answer = if options.is_empty() {
        log::warn!("Cancelling an ACP permission request that offers no choices");
        None
    } else {
        let effect = policy::effect_of(&call);
        let escape_char = context.escape_char;
        let verdict = {
            let (effect, options) = (effect.clone(), options.clone());
            context
                .consult(move |controller, terminal_view_id, ctx| {
                    policy::verdict(
                        controller,
                        &effect,
                        &options,
                        terminal_view_id,
                        escape_char,
                        ctx,
                    )
                })
                .await?
        };
        match verdict {
            ExternalPermissionVerdict::Approve(option) => {
                log::info!("Approving an ACP permission request");
                Some(ExternalAnswer::Chosen(option))
            }
            ExternalPermissionVerdict::Refuse { reason } => {
                log::warn!("Refusing an ACP permission request: {reason}");
                Some(ExternalAnswer::Refused)
            }
            ExternalPermissionVerdict::Ask => {
                log::info!("Putting an ACP permission request to the user");
                let answer = context.ask(call, effect, options.clone(), written).await;
                log::info!(
                    "An ACP permission request was {}",
                    match &answer {
                        Some(answer) if answer.is_refusal() => "refused",
                        Some(_) => "granted",
                        None => "taken back",
                    }
                );
                answer
            }
        }
    };
    let outcome = policy::outcome_of(answer, &options);
    serde_json::to_value(RequestPermissionResponse { outcome }).map_err(RpcError::internal)
}

/// The extension data that carries `system_prompt` on the request that opens a session.
fn session_meta_for_system_prompt(
    harness: Harness,
    system_prompt: Option<&str>,
    capabilities: &SessionCapabilities,
) -> Option<SessionRequestMeta> {
    let system_prompt = system_prompt?;
    match harness {
        Harness::Claude => capabilities
            .supports_system_prompt()
            .then(|| SessionRequestMeta::claude_system_prompt(system_prompt.to_owned())),
        Harness::Antigravity => Some(SessionRequestMeta::antigravity_system_prompt(
            system_prompt.to_owned(),
        )),
        Harness::Codex
        | Harness::Gemini
        | Harness::Pi
        | Harness::Oz
        | Harness::OpenCode
        | Harness::Unknown => None,
    }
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
