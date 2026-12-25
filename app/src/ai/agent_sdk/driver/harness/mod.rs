// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use tempfile::NamedTempFile;
use uuid::Uuid;
use warp_cli::agent::{Harness, HarnessTransport};
use warp_cli::{
    OZ_CLI_ENV, OZ_HARNESS_ENV, OZ_PARENT_RUN_ID_ENV, OZ_RUN_ID_ENV, WARP_CLI_ENV,
    WARP_HARNESS_ENV, WARP_PARENT_RUN_ID_ENV, WARP_RUN_ID_ENV,
};
use warp_core::channel::ChannelState;
use warp_managed_secrets::ManagedSecretValue;
use warpui::{ModelHandle, ModelSpawner, SingletonEntity};

use super::terminal::{CommandHandle, TerminalDriver};

const HARNESS_FAILURE_OUTPUT_MAX_BYTES: usize = 4 * 1024;
const HARNESS_FAILURE_OUTPUT_TRUNCATION_MARKER: &str = "\n… harness output truncated …\n";

fn truncate_harness_failure_output(output: &str) -> String {
    if output.len() <= HARNESS_FAILURE_OUTPUT_MAX_BYTES {
        return output.to_owned();
    }

    let retained_bytes =
        HARNESS_FAILURE_OUTPUT_MAX_BYTES - HARNESS_FAILURE_OUTPUT_TRUNCATION_MARKER.len();
    let prefix_budget = retained_bytes / 2;
    let suffix_budget = retained_bytes - prefix_budget;

    let mut prefix_end = prefix_budget;
    while !output.is_char_boundary(prefix_end) {
        prefix_end -= 1;
    }

    let mut suffix_start = output.len() - suffix_budget;
    while !output.is_char_boundary(suffix_start) {
        suffix_start += 1;
    }

    format!(
        "{}{}{}",
        &output[..prefix_end],
        HARNESS_FAILURE_OUTPUT_TRUNCATION_MARKER,
        &output[suffix_start..]
    )
}

pub(super) fn prepare_harness_failure_output(output: &str) -> String {
    let output = output.trim().to_owned();
    truncate_harness_failure_output(&output)
}
use ai_types::AmbientAgentTaskId;
use cloud_object_models::JSONMCPServer;
use warp_util::path::resolve_executable;

use super::{
    AgentDriver, AgentDriverError, LEGACY_OZ_PARENT_LISTENER_MANAGED_EXTERNALLY_ENV,
    LEGACY_OZ_PARENT_STATE_ROOT_ENV, OZ_MESSAGE_LISTENER_MANAGED_EXTERNALLY_ENV,
    OZ_MESSAGE_LISTENER_STATE_ROOT_ENV, WARP_MESSAGE_LISTENER_MANAGED_EXTERNALLY_ENV,
    WARP_MESSAGE_LISTENER_STATE_ROOT_ENV,
};
use crate::ai::agent_events::AgentEventStreamClient;
use crate::terminal::CLIAgent;
use crate::terminal::cli_agent_sessions::{CLIAgentSessionStatus, CLIAgentSessionsModel};

pub(crate) mod acp;
mod antigravity;
pub(crate) mod claude_code;
mod codex;
pub(crate) mod exit_escalation;
mod gemini;
mod json_utils;
mod pi;
use acp::AcpHarness;
pub(crate) use claude_code::ClaudeHarness;
use codex::CodexHarness;
use gemini::GeminiHarness;
use pi::pi_env_vars;

/// The MCP servers resolved for a third-party harness run, keyed by server name.
#[derive(Debug, Default)]
pub(crate) struct ResolvedMCPServers {
    /// The config each harness writes into its native format.
    pub(crate) configs: HashMap<String, JSONMCPServer>,
    /// The `warp_id` of each server resolved from a managed MCP server or a well-known
    /// integration, with the semantics of `MCPServerConfig.warp_id`.
    pub(crate) warp_ids: HashMap<String, String>,
    /// The installation id of each server, which the native conversation records as
    /// `CallMCPTool.server_id`.
    pub(crate) installation_ids: HashMap<String, Uuid>,
}

/// Trait for third-party agent harnesses that execute prompts via their own CLIs.
///
/// Each new external harness (e.g. Claude, Codex) implements this to be used with local agent runs.
#[cfg_attr(not(target_family = "wasm"), async_trait)]
#[cfg_attr(target_family = "wasm", async_trait(?Send))]
pub(crate) trait ThirdPartyHarness: Send + Sync {
    /// Returns the [`Harness`] variant this implementation corresponds to.
    fn harness(&self) -> Harness;

    /// Returns the CLIAgent type associated with this harness.
    fn cli_agent(&self) -> CLIAgent;

    /// URL to install instructions for this harness's CLI, surfaced in the
    /// default [`validate`] impl when the CLI is not on `PATH`.
    fn install_docs_url(&self) -> Option<&'static str> {
        None
    }

    /// Validate that the harness is ready to run. Default impl checks that the
    /// CLI is installed on `PATH`; override for additional checks.
    fn validate(&self) -> Result<(), AgentDriverError> {
        validate_cli_installed(self.cli_agent().command_prefix(), self.install_docs_url())
    }

    /// Shell command to verify authentication credentials are valid.
    /// Exit code 0 = pass; non-zero = fail.
    fn auth_check_command(&self) -> Option<String> {
        None
    }

    /// Substrings to scan for in the running harness block's output. A hit
    /// indicates the harness can't make a successful API request (e.g.
    /// invalid key, no billing, quota exhausted). The driver matches
    /// case-insensitively against the block's plaintext via the same DFA
    /// machinery used by the find feature.
    fn runtime_error_patterns(&self) -> &'static [&'static str] {
        &[]
    }

    fn runtime_error_patterns_for_run(&self) -> Vec<String> {
        self.runtime_error_patterns()
            .iter()
            .map(|pattern| (*pattern).to_owned())
            .collect()
    }
    /// Whether the harness runs as an interactive CLI agent in the terminal whose progress is
    /// observed through CLI agent session events and hook plugins. Harnesses that drive a native
    /// conversation directly return `false`.
    fn drives_cli_agent_session(&self) -> bool {
        true
    }

    /// Whether the ACP adapter this harness would launch is present on the machine. `None` for
    /// a harness that is not driven over ACP, which never falls back.
    fn acp_adapter(&self) -> Option<AcpAdapter> {
        None
    }

    /// Build a runner for executing this harness with the given prompt.
    ///
    /// Responsible for all harness-specific setup: writing config files (auth,
    /// trust, system prompt, MCP, etc.) and constructing the runner that will
    /// execute the CLI command.
    ///
    /// `resolved_env_vars` contains already-resolved secret env vars (worker
    /// env > typed secrets > raw values precedence already applied).
    ///
    /// `resolved_secrets` provides the raw typed managed secrets so harnesses
    /// can read structured fields (e.g. `base_url`) without relying on env vars.
    #[allow(clippy::too_many_arguments)]
    fn build_runner(
        &self,
        prompt: &str,
        system_prompt: Option<&str>,
        resumption_prompt: Option<&str>,
        working_dir: &Path,
        resume_record: Option<&crate::persistence::HarnessSessionRecord>,
        resume_requested: bool,
        conversation_id: Option<ai_types::AIConversationId>,
        task_id: Option<AmbientAgentTaskId>,
        agent_event_stream_client: Arc<dyn AgentEventStreamClient>,
        terminal_driver: ModelHandle<TerminalDriver>,
        resolved_env_vars: &HashMap<OsString, OsString>,
        resolved_secrets: &HashMap<String, ManagedSecretValue>,
        resolved_mcp_servers: &ResolvedMCPServers,
        third_party_harness_model_id: Option<&str>,
    ) -> Result<Box<dyn HarnessRunner>, AgentDriverError>;
}

/// Harness type for driver dispatch.
pub(crate) enum HarnessKind {
    Oz,
    /// Third-party CLI-backed harness (e.g. Claude, Gemini).
    ThirdParty(Box<dyn ThirdPartyHarness>),
    /// Harnesses that exist in the shared CLI enum but are not supported by the
    /// standalone agent driver.
    Unsupported(Harness),
}

impl HarnessKind {
    /// Corresponding [`Harness`] enum value.
    pub(crate) fn harness(&self) -> Harness {
        match self {
            HarnessKind::Oz => Harness::Oz,
            HarnessKind::ThirdParty(h) => h.harness(),
            HarnessKind::Unsupported(harness) => *harness,
        }
    }
}

impl fmt::Debug for HarnessKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Use the `Display` method on the [`Harness`] enum.
        write!(f, "{}", self.harness())
    }
}

/// Whether a run renders through a native `AIConversation` on the sharer rather than through
/// a CLI agent block in the terminal.
#[allow(dead_code)] // ZapNG has no driver-side native queue binding yet.
pub(crate) fn renders_natively(harness: Harness, transport: HarnessTransport) -> bool {
    match (harness, transport) {
        (Harness::Oz | Harness::Pi | Harness::Antigravity, _) => true,
        (
            Harness::Claude
            | Harness::Codex
            | Harness::Gemini
            | Harness::OpenCode
            | Harness::Unknown,
            HarnessTransport::Acp,
        ) => true,
        (
            Harness::Claude
            | Harness::Codex
            | Harness::Gemini
            | Harness::OpenCode
            | Harness::Unknown,
            HarnessTransport::Pty,
        ) => false,
    }
}

/// The transport a third-party harness is always driven over, regardless of the transport
/// option a run was dispatched with: Pi and Antigravity are only driven over ACP.
/// `None` for a harness whose transport the option selects. Oz is ZapNG's own loop and has no
/// transport at all, so it is `None` too; [`harness_kind`] never consults the option for it.
pub(crate) fn fixed_transport(harness: Harness) -> Option<HarnessTransport> {
    match harness {
        Harness::Pi | Harness::Antigravity => Some(HarnessTransport::Acp),
        Harness::Oz
        | Harness::Claude
        | Harness::Codex
        | Harness::OpenCode
        | Harness::Gemini
        | Harness::Unknown => None,
    }
}

/// Build a [`HarnessKind`] for the given [`Harness`] and transport.
///
/// We shouldn't ever get a `--harness unknown` here because clap should handle
/// it.
pub(crate) fn harness_kind(
    harness: Harness,
    transport: HarnessTransport,
) -> Result<HarnessKind, AgentDriverError> {
    // The transport only selects how a third-party harness is driven; Oz is ZapNG's own loop,
    // so it does not consult it, and a harness with a fixed transport ignores it.
    if harness == Harness::Oz {
        return Ok(HarnessKind::Oz);
    }
    let transport = fixed_transport(harness).unwrap_or(transport);
    match transport {
        HarnessTransport::Pty => match harness {
            Harness::Claude => Ok(HarnessKind::ThirdParty(Box::new(ClaudeHarness))),
            Harness::Codex => Ok(HarnessKind::ThirdParty(Box::new(CodexHarness))),
            Harness::OpenCode => Ok(HarnessKind::Unsupported(Harness::OpenCode)),
            Harness::Gemini => Ok(HarnessKind::ThirdParty(Box::new(GeminiHarness))),
            Harness::Oz | Harness::Pi | Harness::Antigravity | Harness::Unknown => {
                Err(AgentDriverError::InvalidRuntimeState)
            }
        },
        HarnessTransport::Acp => acp_harness_kind(harness),
    }
}

/// Whether the ACP adapter a harness would launch is present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AcpAdapter {
    /// The adapter's program is on `PATH`.
    Available,
    /// It is not, so an ACP run falls back to the terminal transport.
    Missing,
}

/// Why a run requested over ACP is driven over a PTY instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TransportFallbackReason {
    /// No ACP adapter for the harness is installed on `PATH`.
    AdapterMissing,
}

impl TransportFallbackReason {
    /// A bounded label for logs and reports.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::AdapterMissing => "adapter_missing",
        }
    }

    /// What the machine lacks and how to install it, as the notice in the session puts it.
    fn cause(self, harness: Harness) -> String {
        match self {
            Self::AdapterMissing => match harness {
                Harness::Claude => {
                    crate::t!("acp-harness-fallback-adapter-missing-claude")
                }
                Harness::Codex => crate::t!("acp-harness-fallback-adapter-missing-codex"),
                _ => crate::t!("acp-harness-fallback-adapter-missing"),
            },
        }
    }
}

impl fmt::Display for TransportFallbackReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Decides whether a run of `harness` over `transport` falls back to a PTY given whether the
/// ACP adapter is present. Only Claude Code and Codex have a PTY to fall back to: Pi has no
/// interactive CLI, and Gemini over ACP is not driven locally.
pub(crate) fn transport_fallback_reason(
    harness: Harness,
    transport: HarnessTransport,
    adapter: AcpAdapter,
) -> Option<TransportFallbackReason> {
    match (transport, harness, adapter) {
        (HarnessTransport::Acp, Harness::Claude | Harness::Codex, AcpAdapter::Missing) => {
            Some(TransportFallbackReason::AdapterMissing)
        }
        _ => None,
    }
}

/// The line the session shows when a run of `harness` falls back to a PTY, so whoever watches
/// it knows why the run renders in the terminal and what it cannot do.
pub(crate) fn transport_fallback_notice(
    harness: Harness,
    reason: TransportFallbackReason,
) -> String {
    let cause = reason.cause(harness);
    crate::t!(
        "acp-harness-fallback-notice",
        cause = cause.as_str(),
        harness = harness.display_name()
    )
}

/// A command that prints [`transport_fallback_notice`] in the session. The notice is single
/// quoted, which every shell the driver runs prints verbatim, so any single quote is dropped
/// from it first.
pub(crate) fn transport_fallback_notice_command(
    harness: Harness,
    reason: TransportFallbackReason,
) -> String {
    let notice = transport_fallback_notice(harness, reason).replace('\'', "");
    format!("echo '{notice}'")
}

/// Replaces an ACP harness whose adapter is absent with the PTY harness for the same CLI, and
/// records the PTY transport in `transport` so everything that reads it afterwards (the harness
/// environment, the terminal launch, the resume path) follows the fallback. Returns the reason
/// when a fallback happened.
pub(crate) fn apply_transport_fallback(
    kind: &mut HarnessKind,
    transport: &mut HarnessTransport,
) -> Result<Option<TransportFallbackReason>, AgentDriverError> {
    let HarnessKind::ThirdParty(harness) = &*kind else {
        return Ok(None);
    };
    let Some(adapter) = harness.acp_adapter() else {
        return Ok(None);
    };
    let reason = transport_fallback_reason(harness.harness(), *transport, adapter);
    if reason.is_some() {
        *kind = harness_kind(harness.harness(), HarnessTransport::Pty)?;
        *transport = HarnessTransport::Pty;
    }
    Ok(reason)
}

fn acp_harness_kind(harness: Harness) -> Result<HarnessKind, AgentDriverError> {
    match harness {
        Harness::Claude | Harness::Codex | Harness::Gemini | Harness::Pi | Harness::Antigravity => {
            Ok(HarnessKind::ThirdParty(Box::new(AcpHarness::new(harness)?)))
        }
        Harness::Oz | Harness::OpenCode | Harness::Unknown => {
            Err(AgentDriverError::HarnessSetupFailed {
                harness: harness.to_string(),
                reason: format!("The {harness} harness cannot be driven over ACP."),
            })
        }
    }
}

/// URL to install instructions for the harness's CLI.
fn install_docs_url(harness: Harness) -> Option<&'static str> {
    match harness {
        Harness::Claude => Some("https://code.claude.com/docs/en/quickstart"),
        Harness::Codex => Some("https://developers.openai.com/codex/cli"),
        Harness::Gemini => Some("https://geminicli.com/"),
        Harness::Pi => Some("https://github.com/svkozak/pi-acp#install"),
        Harness::Antigravity => Some("https://antigravity.google/docs/cli/install"),
        Harness::Oz | Harness::OpenCode | Harness::Unknown => None,
    }
}

/// Returns the harness's auth-check preflight command, if any.
///
/// The viewer uses this to recognize preflight blocks via exact string
/// equality (so they stay grouped under "Set up environment commands"
/// rather than being mistaken for the main harness invocation, which
/// shares the same CLI prefix).
///
/// Returns `None` for [`Harness::Oz`], for unsupported harnesses, and
/// for any third-party harness whose `auth_check_command` returns `None`
/// (e.g. Gemini today).
pub(crate) fn auth_check_command_for(harness: Harness) -> Option<String> {
    let HarnessKind::ThirdParty(third_party) = harness_kind(harness, HarnessTransport::Pty).ok()?
    else {
        return None;
    };
    third_party.auth_check_command()
}

/// Check that `cli` is installed and on PATH, returning a `HarnessSetupFailed`
/// error with an optional install-docs link when it isn't.
pub(crate) fn validate_cli_installed(
    cli: &str,
    install_docs_url: Option<&str>,
) -> Result<(), AgentDriverError> {
    if resolve_executable(cli).is_none() {
        let mut reason = format!("'{cli}' CLI not found on your machine.");
        if let Some(url) = install_docs_url {
            reason.push_str(&format!(" Install it first: {url}"));
        }
        return Err(AgentDriverError::HarnessSetupFailed {
            harness: cli.into(),
            reason,
        });
    }
    Ok(())
}

fn insert_non_empty_task_env_var(
    env_vars: &mut HashMap<OsString, OsString>,
    key: &'static str,
    value: String,
) {
    if value.is_empty() {
        return;
    }

    env_vars.insert(OsString::from(key), OsString::from(value));
}

/// Writes `value` under every name in `keys`.
///
/// Gives a variable both its `OZ_` and its `WARP_` name from a single value, so the two cannot
/// carry different ones. `task_env_vars_mirror_every_oz_var_to_a_warp_name` fails if a name is
/// listed here under only one of the two spellings.
///
/// Takes `AsRef<OsStr>` rather than `&str` so a path-valued variable stays byte-exact: `OZ_CLI`
/// holds an executable path that agents exec, and a lossy conversion would replace non-UTF-8
/// bytes and leave them unable to launch it.
fn insert_task_env_var_names(
    env_vars: &mut HashMap<OsString, OsString>,
    keys: &[&'static str],
    value: impl AsRef<OsStr>,
) {
    let value = value.as_ref();
    for key in keys {
        env_vars.insert(OsString::from(key), value.to_os_string());
    }
}

fn message_listener_state_root() -> Option<String> {
    [
        OZ_MESSAGE_LISTENER_STATE_ROOT_ENV,
        LEGACY_OZ_PARENT_STATE_ROOT_ENV,
    ]
    .into_iter()
    .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
}

fn task_env_vars_for_harness_name(
    task_id: Option<&AmbientAgentTaskId>,
    parent_run_id: Option<&str>,
    selected_harness: Harness,
) -> HashMap<OsString, OsString> {
    // Sized for the OZ_/WARP_ pairs written below.
    let mut env_vars = HashMap::with_capacity(14);

    if let Some(id) = task_id {
        insert_task_env_var_names(
            &mut env_vars,
            &[OZ_RUN_ID_ENV, WARP_RUN_ID_ENV],
            id.to_string(),
        );
    }

    if let Some(parent_run_id) = parent_run_id.filter(|id| !id.is_empty()) {
        insert_task_env_var_names(
            &mut env_vars,
            &[OZ_PARENT_RUN_ID_ENV, WARP_PARENT_RUN_ID_ENV],
            parent_run_id,
        );
    }

    let cli_path = std::env::current_exe()
        .unwrap_or_else(|_| ChannelState::channel().cli_command_name().into());
    insert_task_env_var_names(&mut env_vars, &[OZ_CLI_ENV, WARP_CLI_ENV], &cli_path);
    // The harness name is only consumed by child telemetry when the child CLI emits
    // `run message *` events.
    insert_task_env_var_names(
        &mut env_vars,
        &[OZ_HARNESS_ENV, WARP_HARNESS_ENV],
        selected_harness.to_string(),
    );
    if selected_harness == Harness::Claude && task_id.is_some() {
        insert_task_env_var_names(
            &mut env_vars,
            &[
                OZ_MESSAGE_LISTENER_MANAGED_EXTERNALLY_ENV,
                WARP_MESSAGE_LISTENER_MANAGED_EXTERNALLY_ENV,
                LEGACY_OZ_PARENT_LISTENER_MANAGED_EXTERNALLY_ENV,
            ],
            "1",
        );
        if let Some(state_root) = message_listener_state_root() {
            insert_task_env_var_names(
                &mut env_vars,
                &[
                    OZ_MESSAGE_LISTENER_STATE_ROOT_ENV,
                    WARP_MESSAGE_LISTENER_STATE_ROOT_ENV,
                    LEGACY_OZ_PARENT_STATE_ROOT_ENV,
                ],
                &state_root,
            );
        }
    }
    // Server URL overrides are disabled on release channels, so there's no
    // override to propagate to child processes there.
    env_vars
}

pub(crate) fn task_env_vars(
    task_id: Option<&AmbientAgentTaskId>,
    parent_run_id: Option<&str>,
    selected_harness: Harness,
) -> HashMap<OsString, OsString> {
    task_env_vars_for_harness_name(task_id, parent_run_id, selected_harness)
}

/// Returns the per-run environment for a third-party harness.
///
/// Claude Code reads its model from `ANTHROPIC_MODEL` on both transports. We use the env var
/// rather than the `--model` CLI flag because the env var is the most reliable mechanism and
/// avoids precedence conflicts with Claude Code's `settings.json`.
///
/// An ACP session additionally selects the model through the protocol, which only accepts
/// values the adapter advertises from Claude Code's model picker. The picker lists aliases
/// such as `opus` and `sonnet`, so `ANTHROPIC_CUSTOM_MODEL_OPTION` adds the requested id as a
/// picker entry and lets the protocol selection match it verbatim.
pub(crate) fn harness_env_vars(
    selected_harness: Harness,
    transport: HarnessTransport,
    third_party_harness_model_id: Option<&str>,
) -> HashMap<OsString, OsString> {
    if selected_harness == Harness::Pi {
        return pi_env_vars().unwrap_or_else(|error| {
            log::warn!("Could not prepare Pi environment: {error:#}");
            HashMap::new()
        });
    }
    let mut env_vars = HashMap::new();
    let Some(model_id) = third_party_harness_model_id.filter(|id| !id.is_empty()) else {
        return env_vars;
    };

    match selected_harness {
        Harness::Claude => {
            env_vars.insert(OsString::from("ANTHROPIC_MODEL"), OsString::from(model_id));
            if transport == HarnessTransport::Acp && model_id != "default" {
                env_vars.insert(
                    OsString::from("ANTHROPIC_CUSTOM_MODEL_OPTION"),
                    OsString::from(model_id),
                );
            }
        }
        Harness::Codex if transport == HarnessTransport::Acp => {
            // The runner already provides isolation; nested bwrap cannot start in its sandbox.
            env_vars.insert(
                OsString::from("INITIAL_AGENT_MODE"),
                OsString::from("agent-full-access"),
            );
        }
        Harness::Oz
        | Harness::OpenCode
        | Harness::Gemini
        | Harness::Codex
        | Harness::Pi
        | Harness::Antigravity
        | Harness::Unknown => {}
    }

    env_vars
}

/// Indicates when the harness conversation is being saved.
/// Implementations may use this to customize the saved data, such as
/// recording additional metadata on completion.
pub(crate) enum SavePoint {
    /// A periodic auto-save to minimize data loss.
    Periodic,
    /// The final save of conversation state, after the harness has completed.
    Final,
    /// A save after the harness reports it finished an agent turn.
    PostTurn,
}

/// Stateful per-run representation of an external harness produced
/// by [`ThirdPartyHarness::build_runner`].
///
/// All `HarnessRunner` methods take `&self` as a parameter, but may mutate internal
/// state. There are no `&mut self` methods, as this would require that the `AgentDriver`
/// store the runner in a mutex and lock it across `await` points.
///
/// The driver uses this to manage the lifecycle of a particular third-party harness.
#[cfg_attr(not(target_family = "wasm"), async_trait)]
#[cfg_attr(target_family = "wasm", async_trait(?Send))]
pub(crate) trait HarnessRunner: Send + Sync {
    fn harness_name(&self) -> &str;

    /// Create local conversation state and start the harness command in the terminal.
    ///
    /// Returns a [`CommandHandle`] that resolves to the exit code. The runner
    /// stores the conversation ID and block ID internally for use in
    /// [`save_conversation`].
    async fn start(
        &self,
        foreground: &ModelSpawner<AgentDriver>,
    ) -> Result<CommandHandle, AgentDriverError>;

    /// Save the current conversation state.
    async fn save_conversation(
        &self,
        save_point: SavePoint,
        foreground: &ModelSpawner<AgentDriver>,
    ) -> Result<()>;

    /// Gracefully ask the harness to exit.
    async fn exit(&self, foreground: &ModelSpawner<AgentDriver>) -> Result<()>;

    /// Sends a follow-up input shortly after [`Self::exit`], without waiting
    /// to see whether it's needed, to retry a dropped write or dismiss a
    /// confirmation the harness may have opened (e.g. Claude Code's
    /// background-task exit confirmation). No-op by default; override for
    /// harnesses with a known follow-up worth sending blind.
    async fn exit_followup(&self, _foreground: &ModelSpawner<AgentDriver>) -> Result<()> {
        Ok(())
    }

    /// Handle a CLI session update such as a prompt submit or completed tool use.
    async fn handle_session_update(&self, _foreground: &ModelSpawner<AgentDriver>) -> Result<()> {
        Ok(())
    }

    /// Whether the harness is between a turn it has cut short and the follow-up that caused it,
    /// or still settling an interrupt. A status change observed in that window is not the run
    /// settling, so the driver must not schedule its exit on it.
    fn is_settling_turn(&self) -> bool {
        false
    }

    /// Clean up any harness-owned background state after the harness exits.
    async fn cleanup(&self, _foreground: &ModelSpawner<AgentDriver>) -> Result<()> {
        Ok(())
    }
}

/// Returns `true` if the terminal tracked by `terminal_driver` has a CLI agent session
/// that is currently in progress.
pub(crate) async fn has_running_cli_agent(
    terminal_driver: &ModelHandle<TerminalDriver>,
    foreground: &ModelSpawner<AgentDriver>,
) -> bool {
    let driver = terminal_driver.clone();
    let Ok(running) = foreground
        .spawn(move |_, ctx| {
            let terminal_view_id = driver.as_ref(ctx).terminal_view().id();
            CLIAgentSessionsModel::handle(ctx)
                .as_ref(ctx)
                .session(terminal_view_id)
                .is_some_and(|s| s.status == CLIAgentSessionStatus::InProgress)
        })
        .await
    else {
        return false;
    };
    running
}

/// Create a [`NamedTempFile`] with the given prefix and write `content` into it.
///
/// Used by third-party harnesses to stage prompts / system prompts on disk
/// before launching the CLI, avoiding shell-quoting issues with complex input.
pub(super) fn write_temp_file(
    prefix: &str,
    content: &str,
    suffix: &str,
) -> Result<NamedTempFile, AgentDriverError> {
    let mut file = tempfile::Builder::new()
        .prefix(prefix)
        .suffix(suffix)
        .tempfile()
        .map_err(|e| {
            AgentDriverError::ConfigBuildFailed(anyhow::anyhow!(
                "Failed to create temp file '{prefix}': {e}"
            ))
        })?;
    file.write_all(content.as_bytes()).map_err(|e| {
        AgentDriverError::ConfigBuildFailed(anyhow::anyhow!(
            "Failed to write temp file '{prefix}': {e}"
        ))
    })?;
    Ok(file)
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
