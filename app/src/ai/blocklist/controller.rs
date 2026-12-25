// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: passed the task id to the title-generation call so the request inspector can group it, and made BYOP auto-compaction fire on the provider's reported usage or the size of the request about to be sent, against the model's own window; a BYOP request refused before it is sent keeps its conversation in the view that holds it; renamed the Warp and Zap names to ZapNG.

//! This module contains core business logic for Agent Mode, primarily sending input to an AI
//! model and receiving output.
//!
//! The `BlocklistAIController` orchestrates state updates and service calls to power the
//! Agent Mode UI.
// Driven by the ACP harness runner in `agent_sdk`, which is not built for wasm.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) mod external_harness;
pub mod input_context;
mod pending_response_streams;
pub mod response_stream;
pub(super) mod shared_session;
mod slash_command;
mod startup_queue;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ai::agent::action_result::{AIAgentActionResultType, FileContext};
use ai::document::AIDocumentId;
use ai::hooks::PromptProvenance;
use ai::llm_id::LLMId;
use ai::skills::{ParsedSkill, SkillPathOrigin, SkillReference};
use ai_types::{
    AIConversationId, AmbientAgentTaskId, EntrypointType, PassiveSuggestionTriggerType, TaskId,
};
use anyhow::anyhow;
use chrono::{DateTime, Local};
use input_context::{input_context_for_request, parse_context_attachments};
use itertools::Itertools;
use parking_lot::FairMutex;
use pending_response_streams::PendingResponseStreams;
pub use slash_command::*;
use warp_cli::agent::Harness;
use warp_core::assertions::safe_assert;
use warp_core::send_telemetry_from_ctx;
use warp_features::FeatureFlag;
use warp_multi_agent_api::client_action::{
    Action, AddMessagesToTask, CreateTask, UpdateTaskDescription,
};
use warp_multi_agent_api::{ClientAction, Task, ToolType, message};
use warp_terminal::model::BlockId;
use warp_terminal::shell::ShellLaunchData;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::{
    AppContext, Entity, EntityId, ModelContext, ModelHandle, SingletonEntity, WeakViewHandle,
    WindowId,
};

use self::response_stream::{
    PendingTitleGeneration, RecoveryBudget, ResponseStream, ResponseStreamEvent,
};
use super::action_model::{BlocklistAIActionEvent, BlocklistAIActionModel};
use super::agent_view::AgentViewEntryOrigin;
use super::context_model::{BlocklistAIContextModel, PendingAttachment, PendingFile};
use super::conversation_selection::{ConversationSelectionEvent, ConversationSelectionHandle};
use super::history_model::{
    BlocklistAIHistoryEvent, BlocklistAIHistoryModel, ConversationStatusUpdate,
};
use super::queued_query::{
    QueuedQueryEvent, QueuedQueryId, QueuedQueryModel, QueuedQueryOrigin, RequestRow,
};
use super::{BlocklistAIInputModel, ResponseStreamId, hooks};
use crate::ai::agent::api::{self, ServerConversationToken};
use crate::ai::agent::conversation::{AIConversation, ConversationDriver, ConversationStatus};
use crate::ai::agent::{
    AIAgentActionResult, AIAgentAttachment, AIAgentContext, AIAgentExchange, AIAgentExchangeId,
    AIAgentInput, AIAgentOutputStatus, AIIdentifiers, CancellationOutcome, CancellationReason,
    DocumentContentAttachmentSource, FinishedAIAgentOutput, MessageId, PassiveSuggestionResultType,
    PassiveSuggestionTrigger, RenderableAIError, RequestCost, RequestMetadata, RunningCommand,
    StaticQueryType, TransientNetworkErrorKind, UserQueryMode,
};
use crate::ai::agent_harness::{AgentHarnessModel, HANDOVER_TOKEN_LIMIT};
use crate::ai::api_error::AIApiError;
use crate::ai::byop_readiness::{
    BlockedByopReadinessError, PendingByopToolResultsError, ReadinessCategory,
    ReadinessDiagnosticCoalescer, ReadinessDiagnosticContext, ReadinessDiagnosticLevel,
    ReadinessTriggerLayer,
};
use crate::ai::document::ai_document_model::{AIDocumentModel, AIDocumentUserEditStatus};
use crate::ai::llms::LLMPreferences;
use crate::ai::skills::{ActiveSkillLookupError, SkillManager};
use crate::global_resource_handles::GlobalResourceHandlesProvider;
use crate::network::NetworkStatus;
use crate::notebooks::editor::model::FileLinkResolutionContext;
use crate::persistence::ModelEvent;
use crate::report_error;
use crate::search::slash_command_menu::static_commands::commands;
use crate::server::telemetry::TelemetryEvent;
use crate::terminal::TerminalView;
use crate::terminal::model::block::{CURSOR_MARKER, formatted_terminal_contents_for_input};
use crate::terminal::model::session::SessionType;
use crate::terminal::model::session::active_session::ActiveSession;
use crate::terminal::model::terminal_model::TerminalModel;
use crate::terminal::shared_session::ParticipantId;
use crate::terminal::ssh::util::InteractiveSshCommand;
use crate::terminal::view::inline_banner::ZeroStatePromptSuggestionType;

#[derive(Debug, Clone)]
pub struct SessionContext {
    session_type: Option<SessionType>,
    shell: Option<ShellLaunchData>,
    current_working_directory: Option<String>,
    /// ZapNG:legacy SSH session(用户在本地 PTY 手敲 `ssh xxx@yyy`,
    /// 远端没装 warp shell hook)的连接信息。`session_type` 仍是 `Local`,
    /// 但 PTY 实际跑在远端,需要在 prompt 里告知 LLM,否则模型默认在本地 OS。
    ssh_connection_info: Option<InteractiveSshCommand>,
    /// 是否为 legacy SSH 会话(`IsSSHWrapperSession::Yes`)。
    is_legacy_ssh: bool,
}

impl SessionContext {
    pub fn from_session(session: &ActiveSession, app: &AppContext) -> Self {
        let session_arc = session.session(app);
        let ssh_connection_info = session_arc
            .as_ref()
            .and_then(|s| s.subshell_info().as_ref())
            .and_then(|info| info.ssh_connection_info.clone());
        let is_legacy_ssh = session_arc
            .as_ref()
            .map(|s| s.is_ssh_wrapper_session())
            .unwrap_or(false);
        SessionContext {
            session_type: session.session_type(app),
            shell: session.shell_launch_data(app),
            current_working_directory: session.current_working_directory().cloned(),
            ssh_connection_info,
            is_legacy_ssh,
        }
    }

    pub fn session_type(&self) -> &Option<SessionType> {
        &self.session_type
    }

    pub fn shell(&self) -> &Option<ShellLaunchData> {
        &self.shell
    }

    pub fn current_working_directory(&self) -> &Option<String> {
        &self.current_working_directory
    }

    /// Returns the remote host ID if this is a `WarpifiedRemote` session with
    /// a connected `RemoteServerClient`.
    pub fn host_id(&self) -> Option<&warp_util::host_id::HostId> {
        match &self.session_type {
            Some(SessionType::WarpifiedRemote { host_id }) => host_id.as_ref(),
            Some(SessionType::Local) | None => None,
        }
    }

    /// Returns `true` if this is a remote session (regardless of whether
    /// the remote server client is connected).
    pub fn is_remote(&self) -> bool {
        matches!(self.session_type, Some(SessionType::WarpifiedRemote { .. }))
    }

    /// ZapNG:legacy SSH 连接信息(host/port),仅在 `is_legacy_ssh()` 为 true 时有意义。
    pub fn ssh_connection_info(&self) -> Option<&InteractiveSshCommand> {
        self.ssh_connection_info.as_ref()
    }

    /// ZapNG:本会话是否为 legacy SSH(用户手敲 ssh,远端无 warp hook)。
    /// 这种会话 `session_type` 仍是 `Local`,但 PTY 实际跑在远端,
    /// `host_info`/`shell` 等画像反映的是本地客户端而非远端 shell。
    pub fn is_legacy_ssh(&self) -> bool {
        self.is_legacy_ssh
    }

    pub fn skill_path_origin(&self) -> SkillPathOrigin {
        match &self.session_type {
            Some(SessionType::WarpifiedRemote {
                host_id: Some(host_id),
            }) => SkillPathOrigin::Remote {
                host_id: host_id.clone(),
            },
            Some(SessionType::WarpifiedRemote { host_id: None }) => SkillPathOrigin::Unavailable,
            Some(SessionType::Local) | None => SkillPathOrigin::Local,
        }
    }

    #[cfg(test)]
    pub fn new_for_test() -> Self {
        SessionContext {
            session_type: None,
            shell: None,
            current_working_directory: None,
            ssh_connection_info: None,
            is_legacy_ssh: false,
        }
    }

    #[cfg(test)]
    pub fn new_for_test_with_session_type(session_type: SessionType) -> Self {
        SessionContext {
            session_type: Some(session_type),
            ..Self::new_for_test()
        }
    }
}

pub enum BlocklistAIControllerEvent {
    /// Emitted when a request is sent to the AI agent API.
    SentRequest {
        contains_user_query: bool,
        /// True when this request is the first send of a previously queued prompt (e.g.
        /// via `/queue` or the auto-queue toggle) rather than a direct user submission.
        /// Subscribers that perform user-submission side effects (e.g. clearing the input
        /// buffer) should skip those effects when this is true — the user may have typed
        /// new input while the agent was busy and we don't want to wipe it.
        is_queued_prompt: bool,
        /// The model ID used for this request. None for slash commands that don't
        /// send a model request (e.g., /fork).
        model_id: LLMId,
        /// The ID of the response stream for this request.
        stream_id: ResponseStreamId,
    },

    /// Emitted when an AI output response is fully received, particularly relevant when output is
    /// being streamed.
    FinishedReceivingOutput {
        stream_id: ResponseStreamId,
        conversation_id: AIConversationId,
    },

    /// Emitted when the export-to-file slash command is executed.
    ExportConversationToFile { filename: Option<String> },

    /// Puts a prompt that could not be sent back into the agent input.
    RestorePrompt { text: String },
}

#[derive(Debug, Clone)]
pub struct RequestInput {
    pub conversation_id: AIConversationId,
    /// Ordered input batches; a task may appear more than once. Empty batches preserve history
    /// exchanges for shared-session viewers without adding a wire input.
    pub input_messages: Vec<(TaskId, Vec<AIAgentInput>)>,
    pub working_directory: Option<String>,
    pub model_id: LLMId,
    pub coding_model_id: LLMId,
    pub cli_agent_model_id: LLMId,
    pub computer_use_model_id: LLMId,
    pub shared_session_response_initiator: Option<ParticipantId>,
    pub request_start_ts: DateTime<Local>,
    pub supported_tools_override: Option<Vec<ToolType>>,
}

struct RequestConversationSnapshot {
    conversation_data: api::ConversationData,
    parent_agent_id: Option<String>,
    agent_name: Option<String>,
}

/// preflight 在每轮迭代里只修复"一种类型"的问题(已持久化结果回收 / 当前输入结果 / finished
/// results / cancellation result),正常一轮请求最多涉及 2~3 种,但极端并发或一次累积多 task 的
/// 结果时需要更多轮才能收敛。这里保留较小的上界以便在真正的死循环时尽早返回 blocked,而不是
/// 静默自旋。
const BYOP_PREFLIGHT_MAX_ITERATIONS: usize = 6;

impl RequestInput {
    fn for_task(
        inputs: Vec<AIAgentInput>,
        task_id: TaskId,
        active_session: &ModelHandle<ActiveSession>,
        shared_session_response_initiator: Option<ParticipantId>,
        conversation_id: AIConversationId,
        terminal_surface_id: EntityId,
        app: &AppContext,
    ) -> Self {
        let mut me = Self::new_with_common_fields(
            conversation_id,
            active_session,
            shared_session_response_initiator,
            terminal_surface_id,
            app,
        );
        me.input_messages.push((task_id, inputs));
        me
    }

    fn for_actions_results(
        action_results: Vec<AIAgentActionResult>,
        context: Arc<[AIAgentContext]>,
        active_session: &ModelHandle<ActiveSession>,
        shared_session_response_initiator: Option<ParticipantId>,
        conversation_id: AIConversationId,
        terminal_surface_id: EntityId,
        app: &AppContext,
    ) -> Self {
        let mut me = Self::new_with_common_fields(
            conversation_id,
            active_session,
            shared_session_response_initiator,
            terminal_surface_id,
            app,
        );
        for result in action_results.into_iter() {
            me.input_messages.push((
                result.task_id.clone(),
                vec![AIAgentInput::ActionResult {
                    result,
                    context: context.clone(),
                }],
            ));
        }
        me
    }

    pub fn all_inputs(&self) -> impl Iterator<Item = &AIAgentInput> {
        self.input_messages.iter().flat_map(|(_, inputs)| inputs)
    }

    pub fn with_supported_tools(mut self, tools: Vec<ToolType>) -> Self {
        self.supported_tools_override = Some(tools);
        self
    }

    /// A turn of a CLI subagent (the agent driving a long-running command) is answered by the
    /// Full Terminal Use model. Set here, before the request enters the history, so that the
    /// history, the request sent and its retries all name the same model. A request for several
    /// tasks keeps the base model.
    fn route_cli_subagent_turn_to_cli_agent_model(&mut self, conversation: &AIConversation) {
        let mut task_ids = self.input_messages.iter().map(|(task_id, _)| task_id);
        let Some(task_id) = task_ids.next() else {
            return;
        };
        if task_ids.any(|other| other != task_id) {
            return;
        }
        if conversation
            .get_task(task_id)
            .is_some_and(|task| task.is_cli_subagent())
        {
            self.model_id = self.cli_agent_model_id.clone();
        }
    }

    fn remove_action_results_by_tool_call_id(&mut self, keys: &HashSet<(String, String)>) -> usize {
        let mut removed = 0;
        for (_, inputs) in self.input_messages.iter_mut() {
            let before = inputs.len();
            inputs.retain(|input| {
                let AIAgentInput::ActionResult { result, .. } = input else {
                    return true;
                };
                !keys.contains(&(result.task_id.to_string(), result.id.to_string()))
            });
            removed += before - inputs.len();
        }
        removed
    }

    fn new_with_common_fields(
        conversation_id: AIConversationId,
        active_session: &ModelHandle<ActiveSession>,
        shared_session_response_initiator: Option<ParticipantId>,
        terminal_surface_id: EntityId,
        app: &AppContext,
    ) -> Self {
        let llm_prefs = LLMPreferences::as_ref(app);
        let model_id = llm_prefs
            .get_active_base_model(app, Some(terminal_surface_id))
            .id
            .clone();
        let coding_model_id = llm_prefs
            .get_active_coding_model(app, Some(terminal_surface_id))
            .id
            .clone();
        let cli_agent_model_id = llm_prefs
            .get_active_cli_agent_model(app, Some(terminal_surface_id))
            .id
            .clone();
        let computer_use_model_id = llm_prefs
            .get_active_computer_use_model(app, Some(terminal_surface_id))
            .id
            .clone();
        let working_directory = active_session
            .as_ref(app)
            .current_working_directory()
            .cloned();

        Self {
            conversation_id,
            input_messages: Default::default(),
            working_directory,
            model_id,
            coding_model_id,
            cli_agent_model_id,
            computer_use_model_id,
            shared_session_response_initiator,
            request_start_ts: Local::now(),
            supported_tools_override: None,
        }
    }
}

/// Controller for Blocklist AI.
///
/// This is responsible for managing and updating blocklist AI state for a single terminal surface.
pub struct BlocklistAIController {
    active_session: ModelHandle<ActiveSession>,
    input_model: ModelHandle<BlocklistAIInputModel>,
    context_model: ModelHandle<BlocklistAIContextModel>,
    action_model: ModelHandle<BlocklistAIActionModel>,
    terminal_model: Arc<FairMutex<TerminalModel>>,

    in_flight_response_streams: PendingResponseStreams,

    /// The ID of the terminal surface this controller is associated with.
    terminal_surface_id: EntityId,
    /// The window the terminal surface belongs to.
    terminal_window_id: WindowId,
    /// The pane's terminal view, used to host an external agent run in that pane.
    terminal_view: WeakViewHandle<TerminalView>,

    should_refresh_available_llms_on_stream_finish: bool,

    shared_session_state: shared_session::SharedSessionState,
    native_prompt_conversation_id: Option<AIConversationId>,
    /// When set, prompts injected into the bound native conversation are handed to an external
    /// harness driving it instead of being sent to Warp's agent.
    external_harness_prompt_sink:
        Option<async_channel::Sender<external_harness::ExternalHarnessPrompt>>,
    /// When set, cancellations of the bound native conversation are handed to the external
    /// harness driving it instead of interrupting the terminal.
    external_harness_cancel_sink:
        Option<async_channel::Sender<external_harness::ExternalHarnessCancel>>,
    /// External harness starts held while ZapNG's own agent compacts the conversation so the
    /// handover fits. The prompt beside each is sent only after the summary is committed.
    pending_harness_starts: HashMap<AIConversationId, PendingHarnessStart>,

    /// Ambient agent task ID attached to this controller. This is a property of the controller, and not an individual
    /// conversation, because the ambient agent task driver owns the entire Warp window working on a task, and any
    /// sessions within it. In the future, one task may span several sessions with background processes.
    ambient_agent_task_id: Option<AmbientAgentTaskId>,

    /// Per-session directory for downloading file attachments.
    /// Set by the agent driver based on the workspace directory (e.g. `{working_dir}/.warp/attachments`).
    attachments_download_dir: Option<std::path::PathBuf>,

    /// Pending auto-resume tasks that are waiting for network connectivity.
    /// These should be cancelled when a new request is sent for the same conversation.
    pending_auto_resume_handles: HashMap<AIConversationId, SpawnedFutureHandle>,
    /// Passive conversations explicitly requested to follow up after actions complete.
    pending_passive_follow_ups: HashSet<AIConversationId>,
    /// Conversations being rewound: their file edits are being restored and their history is
    /// about to be truncated, so no request may be sent for them until that is done.
    rewinds_in_progress: HashSet<AIConversationId>,
    /// Passive suggestion results that should be included with the next request
    /// for a given conversation (e.g. accepted/iterated code diffs that weren't
    /// auto-resumed).
    pending_passive_suggestion_results: HashMap<
        AIConversationId,
        Vec<(
            PassiveSuggestionResultType,
            Option<PassiveSuggestionTrigger>,
        )>,
    >,
    /// BYOP 请求因 readiness 报 PendingToolResults 被暂存的 RequestInput,
    /// 等同 conversation 的 live action 完成、触发 FinishedAction 后由
    /// `flush_pending_byop_request_after_finished_action` 取出并重发,
    /// 避免用户提交的 prompt 被静默丢弃。
    /// 每个 conversation 最多保留 1 条;用户后续直接提交新请求会覆盖。
    pending_byop_requests: HashMap<AIConversationId, PendingByopRequest>,
    /// BYOP auto-compaction: requests held back while the summary stream (the id beside each)
    /// that makes room for them runs. Sent once that stream ends, dropped if it is cancelled.
    byop_requests_awaiting_compaction:
        HashMap<AIConversationId, (ResponseStreamId, PendingByopRequest)>,
    /// Conversations whose next request is the resend of a request held back for compaction,
    /// which is not checked for compaction again.
    byop_compaction_resends: HashSet<AIConversationId>,
    /// ZapNG: the actions the user rejected or stopped, kept until their results are written
    /// into the conversation's history, where they say so to the model.
    byop_declined_actions: crate::ai::agent_providers::tools::declined::DeclinedActions,
    /// Streams whose turn ended over the auto-compaction threshold: once a stream ends with no
    /// tool call left to run, its conversation is summarized.
    byop_auto_compaction_due: HashSet<ResponseStreamId>,
    /// Streams that a provider confirmed did not fit the context window. Each is compacted and
    /// retried once; a second overflow is final.
    byop_overflow_retries: HashSet<ResponseStreamId>,
}

/// 见 `pending_byop_requests`。
struct PendingByopRequest {
    request_input: RequestInput,
    query_metadata: Option<RequestMetadata>,
    default_to_follow_up_on_success: bool,
    recovery: RecoveryBudget,
    is_queued_prompt: bool,
}

/// An external harness start waiting for the compaction that makes its handover fit.
struct PendingHarnessStart {
    harness: Harness,
    /// The agent the conversation was on before the switch, restored when the start fails.
    previous: Option<Harness>,
    prompt: String,
    working_dir: std::path::PathBuf,
    is_queued_prompt: bool,
    /// The summary stream this start waits for; `None` only between inserting the entry and
    /// sending the summary request, or for a start deferred until its pane is back.
    summary_stream_id: Option<ResponseStreamId>,
    /// Completed compactions when the summary was requested, so success can be told apart
    /// from a failed or cancelled summary.
    completed_compactions_before: usize,
    /// The handover already computed for a start deferred until the pane's update returns.
    /// Compaction starts leave this `None` and compute it when the summary commits.
    handover: Option<String>,
    /// Whether this start waits for its terminal pane to come back from being updated. A
    /// prompt fired from inside the pane's update (a steered or queued prompt does) cannot
    /// resolve the pane then; the start runs on the next turn of the event loop.
    waiting_for_pane: bool,
}

/// Who cancels a conversation's turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CancellationRoute {
    /// This client: its in-flight request stream, pending actions, and (for the caller) any
    /// agent-requested command running in the terminal.
    Local,
    /// The external harness driving the conversation, which interrupts its agent over its own
    /// protocol and settles the conversation status afterwards.
    ExternalHarness,
}

enum InputQueryType {
    /// The user submitted query from the input. This may map to [`AIAgentInput::UserQuery`] but may
    /// map to other `AIAgentInput` types depending on various factors.
    UserSubmittedQueryFromInput {
        query: String,
        static_query_type: Option<StaticQueryType>,
        running_command: Option<RunningCommand>,
    },
    /// A custom [`AIInputType`].
    AIInputType { ai_input: AIAgentInput },
}

enum WhichTask {
    NewConversation,
    Task {
        conversation_id: AIConversationId,
        task_id: TaskId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FollowUpTrigger {
    Auto,
    UserRequested,
}

struct InputQuery {
    which_task: WhichTask,
    input_query: InputQueryType,
    /// Additional referenced attachments to include in the query
    /// (e.g. file path references from shared session file uploads).
    additional_attachments: HashMap<String, AIAgentAttachment>,
    /// When `Some`, this submission is a fired queued-prompt row; the send path resolves the
    /// row's stored attachments by this id instead of the live input staging.
    queued_query_id: Option<QueuedQueryId>,
}

impl InputQuery {
    fn query(&self) -> String {
        match &self.input_query {
            InputQueryType::UserSubmittedQueryFromInput { query, .. } => query.clone(),
            InputQueryType::AIInputType { ai_input } => {
                ai_input.display_query().unwrap_or_default()
            }
        }
    }
}

/// A query [`BlocklistAIController::send_query`] has built and may send once the prompt's hooks
/// have run.
struct PreparedQuery {
    inputs: Vec<AIAgentInput>,
    task_id: TaskId,
    conversation_id: AIConversationId,
    entrypoint_type: EntrypointType,
    is_queued_prompt: bool,
}

impl BlocklistAIController {
    /// Returns the bundled-skill catalog origin for this controller's active session.
    pub fn skill_path_origin(&self, ctx: &AppContext) -> SkillPathOrigin {
        SessionContext::from_session(self.active_session.as_ref(ctx), ctx).skill_path_origin()
    }

    /// Creates a controller for a terminal surface.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        input_model: ModelHandle<BlocklistAIInputModel>,
        context_model: ModelHandle<BlocklistAIContextModel>,
        conversation_selection: ConversationSelectionHandle,
        action_model: ModelHandle<BlocklistAIActionModel>,
        active_session: ModelHandle<ActiveSession>,
        terminal_model: Arc<FairMutex<TerminalModel>>,
        terminal_surface_id: EntityId,
        terminal_window_id: WindowId,
        terminal_view: WeakViewHandle<TerminalView>,
        ctx: &mut ModelContext<Self>,
    ) -> Self {
        ctx.subscribe_to_model(&action_model, move |me, _, event, ctx| {
            let BlocklistAIActionEvent::FinishedAction {
                action_id,
                conversation_id,
                cancellation_reason,
            } = event
            else {
                return;
            };
            me.byop_declined_actions.observe_finished_action(
                *conversation_id,
                action_id,
                *cancellation_reason,
            );
            // `FinalizedExternally` (e.g. shell exit) means the conversation status and message
            // is set elsewhere through a dedicated path, so we must not trigger a follow-up or update conversation status here.
            let cancellation_outcome =
                cancellation_reason.map(|reason| reason.conversation_outcome());
            if matches!(
                cancellation_outcome,
                Some(CancellationOutcome::FinalizedExternally)
            ) {
                return;
            }
            let action_model = me.action_model.as_ref(ctx);
            if action_model.has_unfinished_actions_for_conversation(*conversation_id) {
                return;
            }

            let history_model = BlocklistAIHistoryModel::handle(ctx);
            let Some((driver, is_entirely_passive_code_diff, has_failed)) = history_model
                .as_ref(ctx)
                .conversation(conversation_id)
                .map(|conversation| {
                    (
                        conversation.driver(),
                        conversation.is_entirely_passive_code_diff(),
                        matches!(conversation.status(), ConversationStatus::Error),
                    )
                })
            else {
                return;
            };

            // An action that finishes after its conversation was failed (by an agent hook that
            // ended the run while the action was being decided) must not send its result or
            // move the conversation out of `Error`. Nor after the user stopped it: the results
            // wait for the user's next message.
            if !driver.owns_turn_lifecycle()
                || has_failed
                || action_model.is_conversation_stopped(*conversation_id)
            {
                return;
            }

            let Some(finished_action_results) =
                action_model.get_finished_action_results(*conversation_id)
            else {
                return;
            };
            let is_passive_code_diff = is_entirely_passive_code_diff
                && finished_action_results.last().is_some_and(|result| {
                    matches!(result.result, AIAgentActionResultType::RequestFileEdits(_))
                });
            let has_manual_follow_up = me.pending_passive_follow_ups.contains(conversation_id);

            // A `Succeeded` cancellation (e.g. an optimistic long-running-command
            // completion or a revert) is itself the terminal result, so it neither
            // triggers a follow-up nor counts as a cancellation.
            let treat_as_success =
                matches!(cancellation_outcome, Some(CancellationOutcome::Succeeded));
            let should_trigger_follow_up_request = (!is_passive_code_diff
                && !treat_as_success
                && finished_action_results
                    .iter()
                    .any(|result| result.result.should_trigger_request_upon_completion()))
                || has_manual_follow_up;
            if !should_trigger_follow_up_request {
                if matches!(
                    cancellation_outcome,
                    Some(CancellationOutcome::KeepInProgress)
                ) {
                    return;
                }
                // We also check if there's an in-flight req, because it's possible that this
                // subscription callback was queued in response to auto-cancelling pending actions
                // in the process of constructing a request. In such cases, we don't want to update
                // conversation status to Cancelled/Success.
                if !me
                    .in_flight_response_streams
                    .has_active_stream_for_conversation(*conversation_id, ctx)
                {
                    // If the completed actions do not trigger a follow-up request, update conversation
                    // status based on the outcome of the actions.
                    //
                    // (It would otherwise remain `InProgress`, which would be correct, since we'd be
                    // immediately triggering a follow-up request).
                    //
                    // In practice, the only time where this codepath gets triggered is upon completion
                    // of a passive code diff action, where we don't autosend the next request.
                    //
                    // With passive code diffs, its most appropriate to mark the conversation
                    // successful if the passive diff was accepted. In practice, there's only ever
                    // one RequestFileEdits action, so `finished_action_results` at this point
                    // should only have a single element.
                    //
                    // If the user does end up following up on the passive diff-originated conversation,
                    // the status will once again be updated to `InProgress`.
                    if finished_action_results
                        .iter()
                        .all(|result| result.result.is_successful())
                        || treat_as_success
                    {
                        me.hold_or_finalize_turn(*conversation_id, ctx);
                        me.start_held_turn_stop_hooks(*conversation_id, ctx);
                    } else {
                        // This is an imperfect heuristic that practically speaking should have no effect.
                        //
                        // If we actually need to differentiate between the state of a conversation
                        // where actions completed with mixed result statuses (e.g. a mix of
                        // cancelled, error, and success) _and_ we don't automatically send back action
                        // results to the agent, then it'd be worth considering adding a new status
                        // variant.
                        history_model.update(ctx, |history_model, ctx| {
                            history_model.update_conversation_status(
                                me.terminal_surface_id,
                                *conversation_id,
                                ConversationStatus::Cancelled,
                                ctx,
                            );
                        });
                    }
                }
                // Unlock any pending-LRC row so it isn't left locked if the action
                // completes without triggering a follow-up request.
                QueuedQueryModel::handle(ctx).update(ctx, |model, ctx| {
                    model.unlock_pending_lrc_rows(*conversation_id, ctx);
                });
                return;
            }
            let trigger = if has_manual_follow_up {
                FollowUpTrigger::UserRequested
            } else {
                FollowUpTrigger::Auto
            };
            // 优先重发被 readiness 暂存的 BYOP 请求(其中含用户的原始 prompt);
            // 没有则走原 follow-up 路径(只发 finished_action_results)。
            if me.flush_pending_byop_request_after_finished_action(*conversation_id, ctx) {
                QueuedQueryModel::handle(ctx).update(ctx, |model, ctx| {
                    model.unlock_pending_lrc_rows(*conversation_id, ctx);
                });
                return;
            }
            me.send_follow_up_for_conversation(*conversation_id, trigger, ctx);
            // Unlock any query queued during the pre-snapshot window now that the
            // snapshot has been sent.
            QueuedQueryModel::handle(ctx).update(ctx, |model, ctx| {
                model.unlock_pending_lrc_rows(*conversation_id, ctx);
            });
        });

        ctx.subscribe_to_model(&conversation_selection, |me, _, event, ctx| {
            let ConversationSelectionEvent::Deactivated {
                conversation_id,
                final_exchange_count,
                is_exit_before_new_entrance,
            } = event
            else {
                return;
            };
            if *is_exit_before_new_entrance || *final_exchange_count == 0 {
                return;
            }
            let history = BlocklistAIHistoryModel::handle(ctx);
            let Some(conversation) = history.as_ref(ctx).conversation(conversation_id) else {
                return;
            };
            if conversation.is_viewing_shared_session() {
                return;
            }
            if conversation.status().is_in_progress() {
                me.cancel_conversation_progress(
                    *conversation_id,
                    CancellationReason::ManuallyCancelled,
                    ctx,
                );
            }
        });
        // A turn ends as cancelled or failed from many places (a cancelled or errored stream,
        // actions cancelled with nothing to send back, a shell exit, a hook that ended the run),
        // all of which set the status; the status change is the one place that sees them all.
        let history_model = BlocklistAIHistoryModel::handle(ctx);
        ctx.subscribe_to_model(&history_model, |me, _, event, ctx| {
            let BlocklistAIHistoryEvent::UpdatedConversationStatus {
                conversation_id,
                terminal_surface_id,
                update: ConversationStatusUpdate::Changed { prev_status },
                new_status,
            } = event
            else {
                return;
            };
            if *terminal_surface_id == me.terminal_surface_id {
                me.stop_ended_turn(*conversation_id, prev_status, new_status, ctx);
            }
        });

        // A local steering row filed while the conversation is already idle has no turn to ride
        // along with, so start one for it as soon as the queue changes.
        let queue_handle = QueuedQueryModel::handle(ctx);
        ctx.subscribe_to_model(&queue_handle, |me, _, event, ctx| {
            let conversation_id = match event {
                QueuedQueryEvent::Appended {
                    conversation_id, ..
                }
                | QueuedQueryEvent::Removed {
                    conversation_id, ..
                }
                | QueuedQueryEvent::EditCancelled {
                    conversation_id, ..
                }
                | QueuedQueryEvent::RowUnlocked { conversation_id }
                | QueuedQueryEvent::DispatchStateChanged { conversation_id }
                | QueuedQueryEvent::Cleared { conversation_id } => *conversation_id,
                _ => return,
            };
            if let Some(RequestRow::LocalSteering(row)) =
                QueuedQueryModel::as_ref(ctx).next_row_for_request(conversation_id)
            {
                let query_id = row.id();
                me.maybe_dispatch_idle_local_steering_row(conversation_id, query_id, ctx);
            }
        });

        Self {
            input_model,
            context_model,
            action_model,
            active_session,
            terminal_model,
            in_flight_response_streams: PendingResponseStreams::new(),
            terminal_surface_id,
            terminal_window_id,
            terminal_view,
            should_refresh_available_llms_on_stream_finish: false,
            shared_session_state: shared_session::SharedSessionState::default(),
            native_prompt_conversation_id: None,
            external_harness_prompt_sink: None,
            external_harness_cancel_sink: None,
            pending_harness_starts: HashMap::new(),
            ambient_agent_task_id: None,
            attachments_download_dir: None,
            pending_auto_resume_handles: HashMap::new(),
            pending_passive_follow_ups: HashSet::new(),
            pending_passive_suggestion_results: HashMap::new(),
            pending_byop_requests: HashMap::new(),
            byop_requests_awaiting_compaction: HashMap::new(),
            byop_compaction_resends: HashSet::new(),
            byop_declined_actions: Default::default(),
            byop_auto_compaction_due: HashSet::new(),
            byop_overflow_retries: HashSet::new(),
            rewinds_in_progress: HashSet::new(),
        }
    }

    /// Routes a prompt to the agent the conversation is on, when that agent is not ZapNG's own.
    ///
    /// The switch chosen earlier is made current here, at the first prompt after it, never when
    /// it was chosen. A running external harness receives the prompt over its own follow-up sink;
    /// otherwise a new run is hosted in the conversation's pane, resuming the agent's earlier
    /// session there when it has one and handing it the conversation it has not seen.
    ///
    /// Returns `true` when the prompt went to an external harness, so the native request path
    /// must not also send it.
    fn dispatch_harness_if_due(
        &mut self,
        conversation_id: AIConversationId,
        query: &str,
        is_queued_prompt: bool,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        // The prompt that triggered the switch is held while the conversation is compacted. A
        // prompt that arrives meanwhile joins it rather than replacing it or being lost.
        if let Some(pending) = self.pending_harness_starts.get_mut(&conversation_id) {
            if !pending.prompt.is_empty() {
                pending.prompt.push_str("\n\n");
            }
            pending.prompt.push_str(query);
            return true;
        }

        let (target, running, previous) =
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                let previous = model.state(conversation_id, ctx).current();
                let target = model.activate_for_send(conversation_id, ctx);
                (target, model.running(conversation_id, ctx), previous)
            });

        // The switch takes effect here. The run the conversation is leaving must not keep working
        // on it: close its prompt sink, which lets the ACP turn driver close the session. The
        // recorded CLI session stays, so switching back can resume it.
        if let Some(running_harness) = running
            && running_harness != target
        {
            self.end_running_external_run_for_switch(conversation_id, running_harness, ctx);
        }

        if target == Harness::Oz {
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.note_native_send(conversation_id, ctx);
            });
            BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, _ctx| {
                history.set_driver_for_conversation(conversation_id, ConversationDriver::Native);
            });
            return false;
        }

        if running == Some(target)
            && let Some(sink) = self.external_harness_prompt_sink.as_ref()
            && !sink.is_closed()
            && sink
                .try_send(external_harness::ExternalHarnessPrompt {
                    text: query.to_owned(),
                    attachments: Vec::new(),
                })
                .is_ok()
        {
            log::info!(
                "event=prompt_forwarded_to_running_external_harness conversation_id={conversation_id}"
            );
            self.emit_external_harness_sent_request(is_queued_prompt, ctx);
            return true;
        }

        // The previous turn must be out of the way before a notice or the harness opens its own
        // exchange.
        if self.has_active_stream_for_conversation(conversation_id, ctx) {
            let _ = self.cancel_active_conversation_for_follow_up(conversation_id, ctx);
        }

        let working_dir = self
            .active_session
            .as_ref(ctx)
            .current_working_directory()
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let handover_context = AgentHarnessModel::as_ref(ctx).handover_for(
            conversation_id,
            target,
            &working_dir,
            HANDOVER_TOKEN_LIMIT,
            ctx,
        );
        let needs_compaction = handover_context
            .as_ref()
            .is_some_and(|handover| handover.compacted);

        // A handover over the budget is compacted first, and the external run starts only after
        // its summary is committed. Dropping the oldest turns is the fallback for when ZapNG's
        // own agent has no provider to compact with, or the summary fails.
        if needs_compaction {
            let model_id = active_base_model_id(self.terminal_surface_id, ctx);
            if crate::ai::agent_providers::lookup_byop(ctx, &model_id).is_some() {
                let completed_before = BlocklistAIHistoryModel::as_ref(ctx)
                    .conversation(&conversation_id)
                    .map_or(0, |conversation| {
                        conversation.compaction_state.completed().len()
                    });
                self.pending_harness_starts.insert(
                    conversation_id,
                    PendingHarnessStart {
                        harness: target,
                        previous,
                        prompt: query.to_owned(),
                        working_dir: working_dir.clone(),
                        is_queued_prompt,
                        summary_stream_id: None,
                        completed_compactions_before: completed_before,
                        handover: None,
                        waiting_for_pane: false,
                    },
                );
                match self.send_byop_compaction(conversation_id, ctx) {
                    Ok((_, summary_stream_id)) => {
                        if let Some(pending) = self.pending_harness_starts.get_mut(&conversation_id)
                        {
                            pending.summary_stream_id = Some(summary_stream_id);
                        }
                        return true;
                    }
                    Err(error) => {
                        self.pending_harness_starts.remove(&conversation_id);
                        log::warn!(
                            "Could not compact before handing conversation {conversation_id} to \
                             {target}: {error}"
                        );
                        self.show_compaction_unavailable(conversation_id, &error.to_string(), ctx);
                    }
                }
            } else {
                self.show_compaction_unavailable(
                    conversation_id,
                    &crate::t!("agent-harness-compaction-no-provider"),
                    ctx,
                );
            }
        }

        self.start_external_harness(
            conversation_id,
            target,
            previous,
            query.to_owned(),
            handover_context.map(|handover| handover.text),
            working_dir,
            is_queued_prompt,
            ctx,
        )
    }

    /// Ends the external run the conversation is leaving at the moment the switch takes effect.
    ///
    /// Closing its prompt sink is how the driver ends a run: the ACP turn driver stops taking
    /// follow-ups, closes the session and lets its connection end. The CLI session id stays in
    /// `harness_sessions`, so switching back resumes it.
    fn end_running_external_run_for_switch(
        &mut self,
        conversation_id: AIConversationId,
        running_harness: Harness,
        ctx: &mut ModelContext<Self>,
    ) {
        self.release_external_harness_sinks();
        AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
            model.note_run_ended(conversation_id, running_harness, ctx);
        });
        log::info!(
            "event=external_harness_ended_for_switch conversation_id={conversation_id} harness={running_harness}"
        );
    }

    /// The pane's live terminal view, found from the controller's own terminal model.
    ///
    /// The weak handle is minted while the view is being built and can go stale: a view handle
    /// the controller never owned can be dropped while the view is still in its window, and a
    /// view moved to another window keeps its id but not the window it was created in. The
    /// terminal model is the pane's identity and outlives both, so fall back to the view that
    /// wraps this controller's model (preferring the surface id where one matches).
    fn resolve_terminal_view(&self, ctx: &AppContext) -> Option<warpui::ViewHandle<TerminalView>> {
        if let Some(terminal_view) = self.terminal_view.upgrade(ctx) {
            return Some(terminal_view);
        }
        if let Some(terminal_view) =
            ctx.view_with_id::<TerminalView>(self.terminal_window_id, self.terminal_surface_id)
        {
            return Some(terminal_view);
        }

        Self::find_terminal_view_by_model(ctx, self.terminal_surface_id, &self.terminal_model)
    }

    /// Finds the live view that wraps `terminal_model`, preferring `surface_id` where a view
    /// with that id still exists. Scans every window because a view can be transferred.
    fn find_terminal_view_by_model(
        ctx: &AppContext,
        surface_id: EntityId,
        terminal_model: &Arc<FairMutex<TerminalModel>>,
    ) -> Option<warpui::ViewHandle<TerminalView>> {
        let mut same_model = None;
        for window_id in ctx.window_ids() {
            let Some(terminal_views) = ctx.views_of_type::<TerminalView>(window_id) else {
                continue;
            };
            for terminal_view in terminal_views {
                if terminal_view.id() == surface_id {
                    return Some(terminal_view);
                }
                if same_model.is_none()
                    && terminal_view
                        .try_as_ref(ctx)
                        .is_some_and(|view| Arc::ptr_eq(&view.model, terminal_model))
                {
                    same_model = Some(terminal_view);
                }
            }
        }
        same_model
    }

    /// Starts the external run now, or reports why it could not start without sending the prompt
    /// to another agent.
    #[allow(clippy::too_many_arguments)]
    fn start_external_harness(
        &mut self,
        conversation_id: AIConversationId,
        target: Harness,
        previous: Option<Harness>,
        prompt: String,
        handover: Option<String>,
        working_dir: std::path::PathBuf,
        is_queued_prompt: bool,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        if self.resolve_terminal_view(ctx).is_none() {
            // A prompt fired from inside the pane's update (a steered or queued prompt does)
            // cannot resolve the pane: the framework takes the view out of its window while it
            // is being updated. Wait for that update to return and start the run then, instead
            // of reporting the live pane as gone and dropping the prompt.
            self.defer_harness_start_until_the_pane_returns(
                conversation_id,
                target,
                previous,
                prompt,
                handover,
                working_dir,
                is_queued_prompt,
                ctx,
            );
            return true;
        }
        self.start_external_harness_now(
            conversation_id,
            target,
            previous,
            prompt,
            handover,
            working_dir,
            is_queued_prompt,
            ctx,
        );
        true
    }

    /// Runs a harness start whose pane was resolvable, reporting a failure synchronously.
    #[allow(clippy::too_many_arguments)]
    fn start_external_harness_now(
        &mut self,
        conversation_id: AIConversationId,
        target: Harness,
        previous: Option<Harness>,
        prompt: String,
        handover: Option<String>,
        working_dir: std::path::PathBuf,
        is_queued_prompt: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(terminal_view) = self.resolve_terminal_view(ctx) else {
            let error = crate::t!("agent-harness-pane-gone");
            self.handle_harness_start_failure(
                conversation_id,
                target,
                previous,
                &prompt,
                &error,
                ctx,
            );
            return;
        };

        let start = AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
            model.start_run(
                conversation_id,
                target,
                previous,
                prompt.clone(),
                handover,
                working_dir,
                terminal_view,
                ctx,
            )
        });
        match start {
            Ok(()) => {
                self.emit_external_harness_sent_request(is_queued_prompt, ctx);
            }
            Err(error) => {
                self.handle_harness_start_failure(
                    conversation_id,
                    target,
                    previous,
                    &prompt,
                    &error,
                    ctx,
                );
            }
        }
    }

    /// Holds a harness start until the pane's current update returns, then starts it.
    ///
    /// Prompt delivery can run from inside the terminal view's update. The framework takes a
    /// view out of its window while it is being updated, so the pane cannot be resolved then
    /// even though it is alive. The pending entry also makes a prompt that arrives in the same
    /// interval join this start rather than starting a second run.
    #[allow(clippy::too_many_arguments)]
    fn defer_harness_start_until_the_pane_returns(
        &mut self,
        conversation_id: AIConversationId,
        target: Harness,
        previous: Option<Harness>,
        prompt: String,
        handover: Option<String>,
        working_dir: std::path::PathBuf,
        is_queued_prompt: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        self.pending_harness_starts.insert(
            conversation_id,
            PendingHarnessStart {
                harness: target,
                previous,
                prompt,
                working_dir,
                is_queued_prompt,
                summary_stream_id: None,
                completed_compactions_before: 0,
                handover,
                waiting_for_pane: true,
            },
        );
        ctx.spawn(async {}, move |me, (), ctx| {
            let Some(pending) = me.pending_harness_starts.remove(&conversation_id) else {
                return;
            };
            if !pending.waiting_for_pane {
                // A compaction took the entry over while the callback was queued.
                me.pending_harness_starts.insert(conversation_id, pending);
                return;
            }
            me.start_external_harness_now(
                conversation_id,
                pending.harness,
                pending.previous,
                pending.prompt,
                pending.handover,
                pending.working_dir,
                pending.is_queued_prompt,
                ctx,
            );
        });
    }

    /// Shows a failed external start in the conversation, leaves the conversation on its previous
    /// agent, and puts the prompt back in the agent input.
    fn handle_harness_start_failure(
        &mut self,
        conversation_id: AIConversationId,
        target: Harness,
        previous: Option<Harness>,
        prompt: &str,
        error: &str,
        ctx: &mut ModelContext<Self>,
    ) {
        log::warn!("Could not start {target} for conversation {conversation_id}: {error}");
        AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
            model.note_switch_failed(conversation_id, previous, ctx);
        });
        self.show_harness_start_failure(conversation_id, target, previous, prompt, error, ctx);
    }

    /// The user-visible part of a failed external start: the notice and the restored prompt. The
    /// run's failure is reported after `start_run` returns when the adapter starts and then fails
    /// during the handshake, so this is also called from the run's completion callback.
    pub(crate) fn show_harness_start_failure(
        &mut self,
        conversation_id: AIConversationId,
        target: Harness,
        previous: Option<Harness>,
        prompt: &str,
        error: &str,
        ctx: &mut ModelContext<Self>,
    ) {
        let previous = previous.unwrap_or(Harness::Oz);
        let text = crate::t!(
            "agent-harness-start-failed",
            harness = target.display_name(),
            error = error,
            agent = previous.display_name()
        );
        self.append_conversation_notice(conversation_id, text, ctx);
        ctx.emit(BlocklistAIControllerEvent::RestorePrompt {
            text: prompt.to_owned(),
        });
    }

    /// Tells the conversation why the handover could not be compacted and the oldest turns were
    /// left out instead.
    fn show_compaction_unavailable(
        &mut self,
        conversation_id: AIConversationId,
        reason: &str,
        ctx: &mut ModelContext<Self>,
    ) {
        let text = crate::t!("agent-harness-compaction-skipped", reason = reason);
        self.append_conversation_notice(conversation_id, text, ctx);
    }

    /// Appends a finished, agent-authored notice to the conversation. It is an AgentOutput, not
    /// a user query or an error block: it does not become part of the next request's input and
    /// the prompt that failed is still the user's to send again.
    fn append_conversation_notice(
        &mut self,
        conversation_id: AIConversationId,
        text: String,
        ctx: &mut ModelContext<Self>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let Some((root_task_id, conversation_token, task_is_initialized)) =
            BlocklistAIHistoryModel::as_ref(ctx)
                .conversation(&conversation_id)
                .map(|conversation| {
                    let root_task_id = conversation.get_root_task_id().clone();
                    (
                        root_task_id.clone(),
                        conversation
                            .server_conversation_token()
                            .map(|token| token.as_str().to_string())
                            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                        conversation
                            .get_task(&root_task_id)
                            .and_then(|task| task.source())
                            .is_some(),
                    )
                })
        else {
            log::warn!("Cannot show a notice in missing conversation {conversation_id}");
            return;
        };
        let request_input = RequestInput::for_task(
            Vec::new(),
            root_task_id.clone(),
            &self.active_session,
            self.get_current_response_initiator(),
            conversation_id,
            self.terminal_surface_id,
            ctx,
        );
        let stream_id = ResponseStreamId::new_local();
        let skill_path_origin =
            SessionContext::from_session(self.active_session.as_ref(ctx), ctx).skill_path_origin();

        let appended = BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            history.update_conversation_for_new_request_input(
                request_input,
                stream_id.clone(),
                self.terminal_surface_id,
                ctx,
            )
        });
        if let Err(error) = appended {
            log::warn!(
                "Could not open a notice exchange in conversation {conversation_id}: {error}"
            );
            return;
        }
        let init = warp_multi_agent_api::response_event::StreamInit {
            conversation_id: conversation_token,
            request_id: uuid::Uuid::new_v4().to_string(),
            run_id: String::new(),
        };
        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            history.initialize_output_for_response_stream(
                &stream_id,
                conversation_id,
                self.terminal_surface_id,
                init,
                ctx,
            );
        });

        let notice = warp_multi_agent_api::Message {
            fetched_memories: Vec::new(),
            id: uuid::Uuid::new_v4().to_string(),
            task_id: root_task_id.to_string(),
            server_message_data: String::new(),
            citations: Vec::new(),
            message: Some(message::Message::AgentOutput(message::AgentOutput { text })),
            request_id: format!("notice:{}", uuid::Uuid::new_v4()),
            timestamp: Some(prost_types::Timestamp::from(std::time::SystemTime::now())),
        };
        let mut actions = Vec::new();
        if !task_is_initialized {
            actions.push(ClientAction {
                action: Some(Action::CreateTask(CreateTask {
                    task: Some(warp_multi_agent_api::Task {
                        id: root_task_id.to_string(),
                        ..Default::default()
                    }),
                })),
            });
        }
        actions.push(ClientAction {
            action: Some(Action::AddMessagesToTask(AddMessagesToTask {
                task_id: root_task_id.to_string(),
                messages: vec![notice],
            })),
        });
        let applied = BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            history.apply_client_actions(
                &stream_id,
                actions,
                conversation_id,
                self.terminal_surface_id,
                &skill_path_origin,
                ctx,
            )
        });
        if let Err(error) = applied {
            log::warn!("Could not write a notice in conversation {conversation_id}: {error}");
            return;
        }
        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            history.mark_response_stream_completed_successfully(
                &stream_id,
                conversation_id,
                self.terminal_surface_id,
                ctx,
            );
        });
    }

    /// Resumes a held external start once the summary stream for its handover has ended.
    fn resume_pending_harness_start(
        &mut self,
        conversation_id: AIConversationId,
        stream_id: &ResponseStreamId,
        cancelled: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(pending) = self.pending_harness_starts.remove(&conversation_id) else {
            return;
        };
        if pending.summary_stream_id.as_ref() != Some(stream_id) {
            self.pending_harness_starts.insert(conversation_id, pending);
            return;
        }
        let completed = BlocklistAIHistoryModel::as_ref(ctx)
            .conversation(&conversation_id)
            .map_or(0, |conversation| {
                conversation.compaction_state.completed().len()
            });
        let summary_committed = !cancelled && completed > pending.completed_compactions_before;
        let handover = AgentHarnessModel::as_ref(ctx)
            .handover_for(
                conversation_id,
                pending.harness,
                &pending.working_dir,
                HANDOVER_TOKEN_LIMIT,
                ctx,
            )
            .map(|handover| handover.text);
        if !summary_committed {
            self.show_compaction_unavailable(
                conversation_id,
                &crate::t!("agent-harness-compaction-failed"),
                ctx,
            );
        }
        self.start_external_harness(
            conversation_id,
            pending.harness,
            pending.previous,
            pending.prompt,
            handover,
            pending.working_dir,
            pending.is_queued_prompt,
            ctx,
        );
    }

    fn emit_external_harness_sent_request(
        &self,
        is_queued_prompt: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        let model_id = active_base_model_id(self.terminal_surface_id, ctx);
        ctx.emit(BlocklistAIControllerEvent::SentRequest {
            contains_user_query: true,
            is_queued_prompt,
            model_id,
            stream_id: ResponseStreamId::new_local(),
        });
    }

    /// Internal method to send a query to the AI model. External callers should use either
    /// `send_user_query_in_conversation`, `send_user_in_conversation`, or
    /// `send_custom_ai_input_query` instead.
    ///
    /// When the request is sent, a `BlocklistAIEvent::SentRequest` event is emitted containing the
    /// query itself as well as a oneshot `Receiver` that can be `await`-ed to receive the response
    /// from the AI.
    fn send_query(
        &mut self,
        input_query: InputQuery,
        entrypoint_type: EntrypointType,
        // The shared session participant who initiated this query
        // (None if this is not a shared session).
        shared_session_participant_id: Option<ParticipantId>,
        is_queued_prompt: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        // Store the participant who initiated this query before sending
        // so that send_query can use it when creating the exchange.
        if let Some(participant_id) = shared_session_participant_id {
            self.set_current_response_initiator(participant_id);
        }

        let query = input_query.query().to_owned();
        let (conversation_id, task_id) = match input_query.which_task {
            WhichTask::NewConversation => {
                let conversation = self.start_new_conversation_for_request(ctx);
                (conversation.id(), conversation.get_root_task_id().clone())
            }
            WhichTask::Task {
                conversation_id,
                task_id,
            } => (conversation_id, task_id),
        };

        // Drain any queued passive suggestion results for this conversation
        // *before* cancelling progress, since cancel_conversation_progress
        // clears the pending map.
        let pending_passive_results = self
            .pending_passive_suggestion_results
            .remove(&conversation_id)
            .unwrap_or_default();

        let cancellation_reason =
            self.cancel_active_conversation_for_follow_up(conversation_id, ctx);

        // A prompt an agent hook asked for is a message to the model, sent as written: it is not
        // read for a slash command or a mode prefix, which would let a hook skip the prompt
        // boundary.
        let provenance = input_query
            .queued_query_id
            .map_or(PromptProvenance::User, |id| {
                QueuedQueryModel::as_ref(ctx).provenance_for(conversation_id, id)
            });
        let is_hook_follow_up = provenance != PromptProvenance::User;

        if !is_hook_follow_up
            && let Some(slash_command_request) = SlashCommandRequest::from_query(query.as_str())
        {
            // Only fired queued rows carry `queued_query_id`. For those rows, keep slash commands
            // (e.g. queued `/compact`) on the conversation they were queued on; direct slash
            // submissions still re-derive their target from the current UI selection.
            let conversation_id_override = input_query
                .queued_query_id
                .is_some()
                .then_some(conversation_id);
            slash_command_request.send_request(
                self,
                input_query.queued_query_id,
                conversation_id_override,
                ctx,
            );
            return;
        }

        // A conversation switched to an external agent takes effect here, on the first prompt
        // after the choice, including a queued prompt that fires now.
        if !is_hook_follow_up
            && self.dispatch_harness_if_due(conversation_id, &query, is_queued_prompt, ctx)
        {
            return;
        }

        let is_user_submitted_prompt = matches!(
            input_query.input_query,
            InputQueryType::UserSubmittedQueryFromInput { .. }
        );
        // Hooks see a typed prompt as it was typed, including any mode prefix, and a run's
        // first prompt as the server resolved it, when the driver fetched it for them. The copy
        // is only made when a hook could fire, so the inactive path adds nothing beyond the
        // check.
        let prompt_text = hooks::HookRuntime::is_active(ctx)
            .then(|| match &input_query.input_query {
                InputQueryType::UserSubmittedQueryFromInput { .. } => Some(query.clone()),
                InputQueryType::AIInputType {
                    ai_input:
                        AIAgentInput::StartFromAmbientRunPrompt {
                            resolved_prompt: Some(prompt),
                            ..
                        },
                } => Some(prompt.text.clone()),
                InputQueryType::AIInputType { .. } => None,
            })
            .flatten();
        let (query, user_query_mode) = if is_hook_follow_up {
            (query, UserQueryMode::Normal)
        } else if let Some(q) = commands::strip_command_prefix(&query, commands::PLAN_NAME) {
            (q, UserQueryMode::Plan)
        } else {
            (query, UserQueryMode::Normal)
        };

        let should_prepend_finished_action_results = is_user_submitted_prompt;

        let completed_action_results = self.action_model.update(ctx, |action_model, ctx| {
            action_model.cancel_all_pending_actions(
                conversation_id,
                Some(cancellation_reason),
                ctx,
            );
            action_model.drain_finished_action_results(conversation_id)
        });

        let context = input_context_for_request(
            false,
            self.context_model.as_ref(ctx),
            self.active_session.as_ref(ctx),
            Some(conversation_id),
            vec![],
            ctx,
        );
        let mut inputs = if should_prepend_finished_action_results {
            completed_action_results
                .into_iter()
                .map(|result| AIAgentInput::ActionResult {
                    result,
                    context: context.clone(),
                })
                .collect_vec()
        } else {
            // Custom AI inputs like CodeReview are encoded as top-level request
            // variants (`request::input::Type::CodeReview`, etc.), and `convert_input`
            // only emits those variants in the single-input path.
            //
            // Tool call results are encoded differently: they only exist inside
            // `request::input::Type::UserInputs` as `user_input::Input::ToolCallResult`.
            // There is no proto request shape that can represent both a top-level
            // CodeReview-style input and a ToolCallResult in the same request.
            //
            // So if we prepend an ActionResult here, `convert_input` has to fall back
            // to the multi-input `UserInputs` path, where CodeReview is ignored
            // entirely. The stale tool result is preserved, but the custom AI input
            // disappears from the request.
            vec![]
        };

        // Append any queued passive suggestion results that were drained
        // earlier (before cancel_conversation_progress).
        for (suggestion, trigger) in pending_passive_results {
            inputs.push(AIAgentInput::PassiveSuggestionResult {
                trigger,
                suggestion,
                context: context.clone(),
            });
        }

        let additional_attachments = input_query.additional_attachments;
        let queued_query_id = input_query.queued_query_id;
        let ai_input = match input_query.input_query {
            InputQueryType::UserSubmittedQueryFromInput {
                static_query_type,
                running_command,
                ..
            } => {
                // Resolve the attachment set for this submission. The direct-send branch
                // preserves existing behavior: live input staging is still consumed by regular
                // submissions, but fired queued rows read from their row-owned attachment set.
                let prompt_attachments = match queued_query_id {
                    Some(query_id) => QueuedQueryModel::as_ref(ctx)
                        .attachments_for(conversation_id, query_id)
                        .to_vec(),
                    None => self
                        .context_model
                        .as_ref(ctx)
                        .pending_attachments()
                        .to_vec(),
                };

                input_for_query(
                    query,
                    &task_id,
                    conversation_id,
                    static_query_type,
                    user_query_mode,
                    running_command,
                    additional_attachments,
                    prompt_attachments,
                    self.context_model.as_ref(ctx),
                    self.active_session.as_ref(ctx),
                    ctx,
                )
            }
            InputQueryType::AIInputType { ai_input } => ai_input,
        };
        let submitted_prompt = prompt_text.map(|text| hooks::prompt::SubmittedPrompt {
            text,
            attachments: hooks::prompt::attachments_in(&ai_input),
            provenance,
        });
        inputs.push(ai_input);

        let prepared = PreparedQuery {
            inputs,
            task_id,
            conversation_id,
            entrypoint_type,
            is_queued_prompt,
        };
        // After the previous turn's actions are cancelled, so their `tool.failure` precedes this
        // turn's `prompt.submit`. With no hook to wait for, the request goes out right here.
        let model_id = active_base_model_id(self.terminal_surface_id, ctx);
        match hooks::prompt::prepare_turn(
            submitted_prompt,
            model_id,
            conversation_id,
            &self.active_session,
            ctx,
        ) {
            hooks::prompt::TurnPreparation::Ready => {
                self.send_prepared_query(prepared, ctx);
            }
            hooks::prompt::TurnPreparation::Pending(decision) => {
                ctx.spawn(decision, move |me, decision, ctx| {
                    me.conclude_prepared_query(prepared, decision, ctx);
                });
            }
        }
    }

    /// Sends a query whose wait ended in its favor, or puts back what a query that is not sent
    /// took. A turn whose finalization was left to this query is finished if the query does not
    /// go out. A halted prompt that would have started an ambient agent run is announced, since
    /// the run's owner has to end the run.
    fn conclude_prepared_query(
        &mut self,
        prepared: PreparedQuery,
        decision: hooks::prompt::PromptDecision,
        ctx: &mut ModelContext<Self>,
    ) {
        let conversation_id = prepared.conversation_id;
        let outcome = hooks::prompt::finish_turn_preparation(conversation_id, &decision, ctx);
        let sent = if outcome.send {
            self.send_prepared_query(prepared, ctx)
        } else {
            false
        };
        if !sent && outcome.owes_earlier_turn {
            self.settle_turn_after_stop_hooks(conversation_id, ctx);
        }
    }

    /// The second half of [`Self::send_query`]: sends the inputs it prepared. Returns whether
    /// the request went out.
    fn send_prepared_query(
        &mut self,
        prepared: PreparedQuery,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let PreparedQuery {
            inputs,
            task_id,
            conversation_id,
            entrypoint_type,
            is_queued_prompt,
        } = prepared;
        let send_result = self.send_request_input(
            RequestInput::for_task(
                inputs,
                task_id,
                &self.active_session,
                self.get_current_response_initiator(),
                conversation_id,
                self.terminal_surface_id,
                ctx,
            ),
            Some(RequestMetadata {
                is_autodetected_user_query: !self.input_model.as_ref(ctx).is_input_type_locked(),
                entrypoint: entrypoint_type,
                is_auto_resume_after_error: false,
            }),
            /*default_to_follow_up_on_success*/ true,
            RecoveryBudget::fresh(),
            is_queued_prompt,
            ctx,
        );
        if let Err(e) = &send_result {
            if let Some(pending) = e.downcast_ref::<PendingByopToolResultsError>() {
                log::debug!(
                    "[byop-readiness] request is waiting for pending tool result(s) \
                     category={:?} tool_calls={}",
                    pending.category(),
                    pending.tool_call_count()
                );
            } else {
                report_error!(e);
            }
        }
        send_result.is_ok()
    }

    /// Ends a turn that completed: marks the conversation successful, unless a stop hook applies,
    /// in which case the status is held until [`Self::start_held_turn_stop`] has run the hooks
    /// and they have answered.
    fn hold_or_finalize_turn(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        if !hooks::turn::hold_turn(conversation_id, &self.active_session, ctx) {
            self.finalize_turn(conversation_id, ctx);
        }
    }

    /// Runs the stop hooks of a turn [`Self::hold_or_finalize_turn`] held, once the turn's own
    /// stream is out of the way so a follow-up can be sent.
    fn start_held_turn_stop_hooks(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(stop) = hooks::turn::start_turn_stop(conversation_id, ctx) {
            ctx.spawn(
                stop,
                move |me, outcome, ctx| match hooks::turn::resolve_turn_stop(
                    conversation_id,
                    outcome,
                    ctx,
                ) {
                    hooks::turn::TurnStopResolution::Dropped => {}
                    hooks::turn::TurnStopResolution::Finalize => {
                        me.finalize_held_turn(conversation_id, ctx)
                    }
                    hooks::turn::TurnStopResolution::FollowUpQueued => {
                        me.settle_turn_after_stop_hooks(conversation_id, ctx)
                    }
                },
            );
        }
    }

    /// Runs the stop hooks of a turn that a status change ended as cancelled or failed, once the
    /// stream that ended it is out of the way. Nothing here waits for their answer; an Oz run
    /// about to exit on that status does, and calls this itself first, since it may see the
    /// status change before this controller does. A turn fires at most one stop, so the second
    /// call for the same change does nothing.
    pub(crate) fn stop_ended_turn(
        &mut self,
        conversation_id: AIConversationId,
        prev_status: &ConversationStatus,
        new_status: &ConversationStatus,
        ctx: &mut ModelContext<Self>,
    ) {
        let held = hooks::turn::hold_ended_turn(
            conversation_id,
            prev_status,
            new_status,
            &self.active_session,
            ctx,
        );
        if held {
            self.start_ended_turn_stop_hooks(conversation_id, ctx);
        }
    }

    /// Starts the stop hooks of `conversation_id`'s ended turns that are waiting to start, unless
    /// the stream that ended one of them is still being cleaned up, in which case the stream's end
    /// starts them.
    fn start_ended_turn_stop_hooks(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        if self.has_active_stream_for_conversation(conversation_id, ctx) {
            return;
        }
        for stop in hooks::turn::start_ended_turn_stops(conversation_id, ctx) {
            ctx.spawn(stop, move |_, outcome, ctx| {
                hooks::turn::finish_ended_turn_stop(conversation_id, outcome, ctx);
            });
        }
    }

    /// Sends whatever is queued for a conversation whose stop hooks have finished, and marks the
    /// turn successful if nothing took the conversation over. A conversation that is not the one
    /// this surface is working in keeps its queue for the next drain: sending from here would go
    /// through the surface's own prompt path and cancel the conversation the person is in.
    fn settle_turn_after_stop_hooks(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        let is_this_surfaces_conversation = self.native_prompt_conversation_id
            == Some(conversation_id)
            || BlocklistAIHistoryModel::as_ref(ctx)
                .active_conversation_id(self.terminal_surface_id)
                == Some(conversation_id);
        if is_this_surfaces_conversation && !self.turn_in_flight(conversation_id, ctx) {
            self.dispatch_queued_warp_agent_prompt(conversation_id, None, ctx);
        }
        hooks::turn::end_follow_up_wait(conversation_id, ctx);
        if self.turn_in_flight(conversation_id, ctx) {
            return;
        }
        hooks::turn::warn_if_follow_up_still_queued(conversation_id, ctx);
        self.finalize_held_turn(conversation_id, ctx);
    }

    /// Whether a turn is under way in `conversation_id`: a prompt waiting to be sent, a stream
    /// in flight, or actions still pending or running between a stream's end and the request
    /// that carries their results.
    fn turn_in_flight(&self, conversation_id: AIConversationId, ctx: &AppContext) -> bool {
        hooks::prompt::is_pending(conversation_id, ctx)
            || self.has_active_stream_for_conversation(conversation_id, ctx)
            || self
                .action_model
                .as_ref(ctx)
                .has_unfinished_actions_for_conversation(conversation_id)
    }

    /// Finalizes a turn whose success was held, unless something else settled the conversation's
    /// status or a turn is under way in the meantime, and lets in orchestration events that
    /// waited for the status.
    fn finalize_held_turn(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        let is_in_progress = BlocklistAIHistoryModel::as_ref(ctx)
            .conversation(&conversation_id)
            .is_some_and(|conversation| conversation.status().is_in_progress());
        if is_in_progress && !self.turn_in_flight(conversation_id, ctx) {
            self.finalize_turn(conversation_id, ctx);
        }
    }

    fn finalize_turn(&mut self, conversation_id: AIConversationId, ctx: &mut ModelContext<Self>) {
        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
            history_model.update_conversation_status(
                self.terminal_surface_id,
                conversation_id,
                ConversationStatus::Success,
                ctx,
            );
        });
    }

    /// Populates plan documents from user query to AIDocumentModel if not already present.
    /// Parses attachments from query and creates AI documents for any user-attached plans.
    /// This is split from parse_context_attachments to run later in the pipeline when new conversations are created.
    fn maybe_populate_plans_for_ai_document_model(
        &self,
        referenced_attachments: &HashMap<String, AIAgentAttachment>,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        // Get file link resolution context from active session
        let session = self.active_session.as_ref(ctx);
        let file_link_resolution_context =
            session
                .current_working_directory()
                .cloned()
                .map(|working_directory| FileLinkResolutionContext {
                    working_directory,
                    shell_launch_data: session.shell_launch_data(ctx),
                });

        for attachment in referenced_attachments.values() {
            let AIAgentAttachment::DocumentContent {
                document_id,
                content,
                source,
                ..
            } = attachment
            else {
                continue;
            };
            if !matches!(*source, DocumentContentAttachmentSource::UserAttached) {
                continue;
            }
            let document_id = match AIDocumentId::try_from(document_id.as_str()) {
                Ok(id) => id,
                Err(_) => {
                    log::warn!("Invalid ai_document_id in document content: {document_id}");
                    continue;
                }
            };

            // Skip if document already exists in the model
            let ai_document_model = AIDocumentModel::as_ref(ctx);
            if ai_document_model
                .get_current_document(&document_id)
                .is_some()
            {
                continue;
            }

            // ZapNG 本地化:plan 只存本地 SQLite。会话恢复时如果 plan 不在内存中,
            // 从 attachment 携带的 content 重建。title 从 attachment 调用方没携带,
            // 先用默认 planning 标题占位；apply_persisted_content 恢复时会被 SQLite 中存的 title 覆盖。
            AIDocumentModel::handle(ctx).update(ctx, |model, model_ctx| {
                model.create_document_with_id(
                    document_id,
                    ai::document::DEFAULT_PLANNING_DOCUMENT_TITLE,
                    content.clone(),
                    conversation_id,
                    file_link_resolution_context.clone(),
                    model_ctx,
                );
            });
        }
    }

    pub fn send_user_query_in_new_conversation(
        &mut self,
        query: String,
        static_query_type: Option<StaticQueryType>,
        entrypoint_type: EntrypointType,
        participant_id: Option<ParticipantId>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.send_user_query_in_new_conversation_internal(
            query,
            static_query_type,
            entrypoint_type,
            participant_id,
            /*is_queued_prompt*/ false,
            /*queued_query_id*/ None,
            ctx,
        );
    }

    /// Sends the first submission of a previously queued user prompt into a new conversation.
    /// Same as [`Self::send_user_query_in_new_conversation`] but marks the emitted
    /// `SentRequest` event so UI subscribers (e.g. the input editor) know not to treat
    /// this as a direct user submission and therefore not clear the input buffer.
    pub fn send_queued_user_query_in_new_conversation(
        &mut self,
        query: String,
        static_query_type: Option<StaticQueryType>,
        entrypoint_type: EntrypointType,
        participant_id: Option<ParticipantId>,
        queued_query_id: QueuedQueryId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.send_user_query_in_new_conversation_internal(
            query,
            static_query_type,
            entrypoint_type,
            participant_id,
            /*is_queued_prompt*/ true,
            Some(queued_query_id),
            ctx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn send_user_query_in_new_conversation_internal(
        &mut self,
        query: String,
        static_query_type: Option<StaticQueryType>,
        entrypoint_type: EntrypointType,
        participant_id: Option<ParticipantId>,
        is_queued_prompt: bool,
        queued_query_id: Option<QueuedQueryId>,
        ctx: &mut ModelContext<Self>,
    ) {
        let participant_id = participant_id.or_else(|| self.get_sharer_participant_id());
        let running_command = {
            let terminal_model = self.terminal_model.lock();
            get_running_command(&terminal_model)
        };
        if let Some(running_command) = running_command {
            let conversation_id = self.start_new_conversation_for_request(ctx).id();
            let history_model = BlocklistAIHistoryModel::handle(ctx);
            let task_id = match history_model.update(ctx, |history_model, ctx| {
                history_model.create_cli_subagent_task_for_conversation(
                    running_command.block_id.clone(),
                    conversation_id,
                    self.terminal_surface_id,
                    ctx,
                )
            }) {
                Ok(task_id) => task_id,
                Err(e) => {
                    report_error!(
                        anyhow::Error::new(e)
                            .context("Could not create CLI subagent task optimistically")
                    );
                    return;
                }
            };
            self.send_query(
                InputQuery {
                    which_task: WhichTask::Task {
                        conversation_id,
                        task_id,
                    },
                    input_query: InputQueryType::UserSubmittedQueryFromInput {
                        query,
                        static_query_type,
                        running_command: Some(running_command),
                    },
                    additional_attachments: HashMap::new(),
                    queued_query_id,
                },
                entrypoint_type,
                participant_id,
                is_queued_prompt,
                ctx,
            );
        } else {
            self.send_query(
                InputQuery {
                    which_task: WhichTask::NewConversation,
                    input_query: InputQueryType::UserSubmittedQueryFromInput {
                        query,
                        static_query_type,
                        running_command: None,
                    },
                    additional_attachments: HashMap::new(),
                    queued_query_id,
                },
                entrypoint_type,
                participant_id,
                is_queued_prompt,
                ctx,
            );
        }
    }

    /// Sends a query into an existing conversation as an agent-initiated request.
    /// This is the agent-initiated counterpart to `send_user_query_in_conversation`.
    pub fn send_agent_query_in_conversation(
        &mut self,
        query: String,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.send_user_query_in_conversation_internal(
            query,
            conversation_id,
            None,
            false,
            HashMap::new(),
            EntrypointType::AgentInitiated,
            /*is_queued_prompt*/ false,
            /*queued_query_id*/ None,
            ctx,
        );
    }

    /// Sends the given user query to the AI model, returning whether it
    /// reached the shared request dispatch path.
    pub fn send_user_query_in_conversation(
        &mut self,
        query: String,
        conversation_id: AIConversationId,
        participant_id: Option<ParticipantId>,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        self.send_user_query_in_conversation_internal(
            query,
            conversation_id,
            participant_id,
            false, // skip_running_command_detection
            HashMap::new(),
            EntrypointType::UserInitiated,
            /*is_queued_prompt*/ false,
            /*queued_query_id*/ None,
            ctx,
        )
    }

    /// Sends the first submission of a previously queued user prompt into an existing conversation.
    /// Same as [`Self::send_user_query_in_conversation`] but marks the emitted `SentRequest`
    /// event so UI subscribers (e.g. the input editor) know not to treat this as a direct
    /// user submission and therefore not clear the input buffer.
    pub fn send_queued_user_query_in_conversation(
        &mut self,
        query: String,
        conversation_id: AIConversationId,
        participant_id: Option<ParticipantId>,
        queued_query_id: QueuedQueryId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.send_user_query_in_conversation_internal(
            query,
            conversation_id,
            participant_id,
            false, // skip_running_command_detection
            HashMap::new(),
            EntrypointType::UserInitiated,
            /*is_queued_prompt*/ true,
            Some(queued_query_id),
            ctx,
        );
    }

    /// Sends the given user query to the AI model, with additional referenced attachments.
    pub fn send_user_query_in_conversation_with_attachments(
        &mut self,
        query: String,
        conversation_id: AIConversationId,
        participant_id: Option<ParticipantId>,
        additional_attachments: HashMap<String, AIAgentAttachment>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.send_user_query_in_conversation_internal(
            query,
            conversation_id,
            participant_id,
            false, // skip_running_command_detection
            additional_attachments,
            EntrypointType::UserInitiated,
            /*is_queued_prompt*/ false,
            /*queued_query_id*/ None,
            ctx,
        );
    }

    /// Sends the given user query to the AI model, skipping long running command detection.
    /// We use this when we fork a conversation and immediately send an initial query, to avoid
    /// a race condition where restored command blocks may appear long running when the initial query is sent,
    /// causing the query to go to the lrc subagent.
    pub fn send_user_query_in_conversation_no_lrc_subagent(
        &mut self,
        query: String,
        conversation_id: AIConversationId,
        participant_id: Option<ParticipantId>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.send_user_query_in_conversation_internal(
            query,
            conversation_id,
            participant_id,
            true, // skip_running_command_detection
            HashMap::new(),
            EntrypointType::UserInitiated,
            /*is_queued_prompt*/ false,
            /*queued_query_id*/ None,
            ctx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn send_user_query_in_conversation_internal(
        &mut self,
        query: String,
        conversation_id: AIConversationId,
        participant_id: Option<ParticipantId>,
        skip_running_command_detection: bool,
        additional_attachments: HashMap<String, AIAgentAttachment>,
        entrypoint_type: EntrypointType,
        is_queued_prompt: bool,
        queued_query_id: Option<QueuedQueryId>,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let is_viewer = self
            .terminal_model
            .lock()
            .shared_session_status()
            .is_viewer();
        if is_viewer {
            report_error!("Viewers should never attempt to send queries directly");
        }

        // Ensure we capture all pending context blocks before promoting and attaching them to the conversation.
        let context_block_ids = self
            .context_model
            .as_ref(ctx)
            .pending_context_block_ids()
            .clone();

        let (promoted_blocks, task_id, running_command) = {
            let mut terminal_model = self.terminal_model.lock();
            terminal_model
                .block_list_mut()
                .associate_blocks_with_conversation(context_block_ids.iter(), conversation_id);

            // Promote all blocks that are pending for this conversation to attached.
            // This happens at query submission time, making blocks permanently associated with the conversation.
            let promoted_blocks = terminal_model
                .block_list_mut()
                .promote_blocks_to_attached_from_conversation(conversation_id);

            let active_block = terminal_model.block_list().active_block();
            let running_command_opt = if !skip_running_command_detection {
                get_running_command(&terminal_model)
            } else {
                None
            };

            let (task_id, running_command) = if let Some(running_command) = running_command_opt {
                let history_model = BlocklistAIHistoryModel::handle(ctx);
                match history_model.update(ctx, |history_model, ctx| {
                    history_model.create_cli_subagent_task_for_conversation(
                        running_command.block_id.clone(),
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    )
                }) {
                    Ok(task_id) => (task_id, Some(running_command)),
                    Err(e) => {
                        report_error!(
                            anyhow::Error::new(e)
                                .context("Could not create CLI subagent task optimistically")
                        );
                        return false;
                    }
                }
            } else if let Some(task_id) = active_block
                .is_agent_monitoring()
                .then(|| active_block.agent_interaction_metadata())
                .flatten()
                .filter(|metadata| metadata.conversation_id() == &conversation_id)
                .and_then(|metadata| metadata.subagent_task_id().cloned())
            {
                (task_id, None)
            } else {
                let history_model = BlocklistAIHistoryModel::as_ref(ctx);
                let Some(conversation) = history_model.conversation(&conversation_id) else {
                    report_error!(
                        "Tried to send follow-up query for non-existent conversation",
                        extra: { "conversation_id" => ?conversation_id }
                    );
                    return false;
                };

                (conversation.get_root_task_id().clone(), None)
            };

            (promoted_blocks, task_id, running_command)
        };

        // Persist the updated visibility for each promoted block
        if !promoted_blocks.is_empty()
            && let Some(sender) = GlobalResourceHandlesProvider::as_ref(ctx)
                .get()
                .model_event_sender
                .as_ref()
        {
            for (block_id, agent_view_visibility) in promoted_blocks {
                if let Err(e) = sender.send(ModelEvent::UpdateBlockAgentViewVisibility {
                    block_id: block_id.to_string(),
                    agent_view_visibility: agent_view_visibility.into(),
                }) {
                    report_error!(
                        anyhow::Error::new(e)
                            .context("Error sending UpdateBlockAgentViewVisibility event")
                    );
                }
            }
        }

        let participant_id = participant_id.or_else(|| self.get_sharer_participant_id());
        self.send_query(
            InputQuery {
                which_task: WhichTask::Task {
                    conversation_id,
                    task_id,
                },
                input_query: InputQueryType::UserSubmittedQueryFromInput {
                    query,
                    static_query_type: None,
                    running_command,
                },
                additional_attachments,
                queued_query_id,
            },
            entrypoint_type,
            participant_id,
            is_queued_prompt,
            ctx,
        );
        true
    }

    /// Sends a request triggered by a zero-state prompt suggestion.
    pub fn send_zero_state_prompt_suggestion(
        &mut self,
        query_type: ZeroStatePromptSuggestionType,
        ctx: &mut ModelContext<Self>,
    ) {
        let participant_id = self.get_sharer_participant_id();
        self.send_query(
            InputQuery {
                which_task: WhichTask::NewConversation,
                input_query: InputQueryType::UserSubmittedQueryFromInput {
                    query: query_type.query().to_string(),
                    static_query_type: query_type.static_query_type(),
                    running_command: None,
                },
                additional_attachments: HashMap::new(),
                queued_query_id: None,
            },
            EntrypointType::ZeroStateAgentModePromptSuggestion,
            participant_id,
            /*is_queued_prompt*/ false,
            ctx,
        );
    }

    /// Sends a custom [`AIAgentInput`] query.
    pub fn send_custom_ai_input_query(
        &mut self,
        ai_input: AIAgentInput,
        ctx: &mut ModelContext<Self>,
    ) {
        let participant_id = self.get_sharer_participant_id();
        let target_conversation =
            if matches!(ai_input, AIAgentInput::StartFromAmbientRunPrompt { .. }) {
                self.native_prompt_conversation_id
                    .or_else(|| self.context_model.as_ref(ctx).selected_conversation_id(ctx))
            } else {
                self.context_model.as_ref(ctx).selected_conversation_id(ctx)
            };
        let which_task = match target_conversation {
            Some(id) => {
                let Some(conversation) = BlocklistAIHistoryModel::as_ref(ctx).conversation(&id)
                else {
                    report_error!(
                        "Tried to send custom AI input query as follow-up in non-existent conversation"
                    );
                    return;
                };
                WhichTask::Task {
                    conversation_id: conversation.id(),
                    task_id: conversation.get_root_task_id().clone(),
                }
            }
            None => WhichTask::NewConversation,
        };
        self.send_query(
            InputQuery {
                which_task,
                input_query: InputQueryType::AIInputType { ai_input },
                additional_attachments: HashMap::new(),
                queued_query_id: None,
            },
            EntrypointType::UserInitiated,
            participant_id,
            /*is_queued_prompt*/ false,
            ctx,
        )
    }

    pub fn send_slash_command_request(
        &mut self,
        slash_command: SlashCommandRequest,
        ctx: &mut ModelContext<Self>,
    ) {
        // Slash commands are a fresh user turn; mirror `send_query`'s
        // cancel-and-resend so we don't trip `send_request_input`'s in-flight
        // invariant.
        if let Some(conversation_id) = slash_command.conversation_id(self, ctx) {
            self.cancel_active_conversation_for_follow_up(conversation_id, ctx);
        }
        slash_command.send_request(self, None, None, ctx);
    }
    /// Starts the create-project agent flow with the supplied project description.
    pub fn send_create_new_project_request(&mut self, query: String, ctx: &mut ModelContext<Self>) {
        self.send_slash_command_request(SlashCommandRequest::CreateNewProject { query }, ctx);
    }

    /// Cancel any in-flight progress on the active conversation in preparation
    /// for sending a follow-up turn that will land on `target_conversation_id`.
    /// Without this pre-cancel, [`Self::send_request_input`] would trip its
    /// in-flight invariant when the new turn re-uses an existing conversation.
    ///
    /// Returns the [`CancellationReason::FollowUpSubmitted`] reason used so
    /// callers can reuse it for downstream side effects (e.g. cancelling
    /// pending actions on the target conversation).
    fn cancel_active_conversation_for_follow_up(
        &mut self,
        target_conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) -> CancellationReason {
        let active_conversation_id =
            BlocklistAIHistoryModel::as_ref(ctx).active_conversation_id(self.terminal_surface_id);
        let reason = CancellationReason::FollowUpSubmitted {
            is_for_same_conversation: active_conversation_id
                .is_some_and(|id| id == target_conversation_id),
        };
        if let Some(active_conversation_id) = active_conversation_id {
            self.cancel_conversation_progress(active_conversation_id, reason, ctx);
        }
        reason
    }

    /// Resolves a skill reference against this controller's active execution host.
    pub(crate) fn resolve_skill_for_invocation(
        &self,
        reference: &SkillReference,
        ctx: &AppContext,
    ) -> Result<ParsedSkill, ActiveSkillLookupError> {
        let path_origin = self.skill_path_origin(ctx);
        SkillManager::handle(ctx)
            .as_ref(ctx)
            .active_skill_by_reference_with_origin(reference, &path_origin, ctx)
            .cloned()
    }

    /// Sends an already-resolved skill invocation through the shared slash-command request path.
    pub(crate) fn send_resolved_skill_invocation(
        &mut self,
        skill: ParsedSkill,
        user_query: Option<String>,
        queued_query_id: Option<QueuedQueryId>,
        conversation_id: Option<AIConversationId>,
        ctx: &mut ModelContext<Self>,
    ) {
        let request = SlashCommandRequest::InvokeSkill { skill, user_query };
        if let Some(query_id) = queued_query_id {
            self.send_queued_slash_command_request(request, query_id, conversation_id, ctx);
        } else {
            self.send_slash_command_request(request, ctx);
        }
    }

    /// Resolves and sends a skill invocation for surfaces that do not need intermediate UI work.
    pub fn send_invoke_skill_request(
        &mut self,
        reference: SkillReference,
        user_query: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), ActiveSkillLookupError> {
        let skill = self.resolve_skill_for_invocation(&reference, ctx)?;
        self.send_resolved_skill_invocation(skill, user_query, None, None, ctx);
        Ok(())
    }

    /// Same as [`Self::send_slash_command_request`] but marks the emitted `SentRequest`
    /// event as a queued prompt submission so UI subscribers (e.g. the input editor)
    /// don't clear the input buffer on the auto-send.
    pub fn send_queued_slash_command_request(
        &mut self,
        slash_command: SlashCommandRequest,
        queued_query_id: QueuedQueryId,
        conversation_id: Option<AIConversationId>,
        ctx: &mut ModelContext<Self>,
    ) {
        slash_command.send_request(self, Some(queued_query_id), conversation_id, ctx);
    }

    /// Mark a conversation to follow up after its actions complete and attempt to send immediately
    /// if results are already available.
    pub fn request_follow_up_after_actions(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.pending_passive_follow_ups.insert(conversation_id);

        if self
            .in_flight_response_streams
            .has_active_stream_for_conversation(conversation_id, ctx)
        {
            return;
        }

        let has_pending_actions = self
            .action_model
            .as_ref(ctx)
            .get_pending_actions_for_conversation(&conversation_id)
            .next()
            .is_some();
        if has_pending_actions {
            return;
        }

        let finished_action_results = self
            .action_model
            .as_ref(ctx)
            .get_finished_action_results(conversation_id);
        if finished_action_results.is_some_and(|results| !results.is_empty()) {
            self.send_follow_up_for_conversation(
                conversation_id,
                FollowUpTrigger::UserRequested,
                ctx,
            );
        }
    }

    /// Sends a custom AI input, building context from the current session.
    pub fn send_ai_input_with_context(
        &mut self,
        build_input: impl FnOnce(Arc<[AIAgentContext]>) -> AIAgentInput,
        ctx: &mut ModelContext<Self>,
    ) {
        let context = input_context_for_request(
            false,
            self.context_model.as_ref(ctx),
            self.active_session.as_ref(ctx),
            None,
            vec![],
            ctx,
        );
        self.send_custom_ai_input_query(build_input(context), ctx);
    }

    /// Sends the result of a passive suggestion (accepted/rejected code diff or
    /// prompt) back to the model so it can continue with accurate context.
    pub fn send_passive_suggestion_result(
        &mut self,
        conversation_id: Option<AIConversationId>,
        suggestion: PassiveSuggestionResultType,
        trigger: Option<PassiveSuggestionTrigger>,
        ctx: &mut ModelContext<Self>,
    ) {
        let which_task = match conversation_id {
            Some(id) => {
                let Some(conversation) = BlocklistAIHistoryModel::as_ref(ctx).conversation(&id)
                else {
                    report_error!(
                        "[passive-suggestion-result] conversation not found",
                        extra: { "id" => ?id }
                    );
                    return;
                };
                WhichTask::Task {
                    conversation_id: conversation.id(),
                    task_id: conversation.get_root_task_id().clone(),
                }
            }
            None => WhichTask::NewConversation,
        };

        let context = input_context_for_request(
            false,
            self.context_model.as_ref(ctx),
            self.active_session.as_ref(ctx),
            conversation_id,
            vec![],
            ctx,
        );

        let participant_id = self.get_sharer_participant_id();
        let trigger_type = trigger.as_ref().map(PassiveSuggestionTriggerType::from);
        log::debug!(
            "[passive-suggestions] sending result: trigger={}, trigger_type={:?}",
            if trigger.is_some() { "Some" } else { "None" },
            trigger_type,
        );
        self.send_query(
            InputQuery {
                which_task,
                input_query: InputQueryType::AIInputType {
                    ai_input: AIAgentInput::PassiveSuggestionResult {
                        trigger,
                        suggestion,
                        context,
                    },
                },
                additional_attachments: HashMap::new(),
                queued_query_id: None,
            },
            EntrypointType::TriggerPassiveSuggestion {
                trigger: trigger_type,
            },
            participant_id,
            /*is_queued_prompt*/ false,
            ctx,
        );
    }

    /// Queues a passive suggestion result to be included with the next request
    /// for the given conversation. Use this instead of `send_passive_suggestion_result`
    /// when the result should not trigger an immediate server request (e.g. the user
    /// accepted a code diff without auto-resuming).
    pub fn queue_passive_suggestion_result(
        &mut self,
        conversation_id: AIConversationId,
        suggestion: PassiveSuggestionResultType,
        trigger: Option<PassiveSuggestionTrigger>,
    ) {
        self.pending_passive_suggestion_results
            .entry(conversation_id)
            .or_default()
            .push((suggestion, trigger));
    }

    /// Whether `conversation_id` is in a state where a local steering prompt can be appended to
    /// its current turn. The prompt must land on a turn this client authors, in a conversation
    /// that is still healthy and whose next request will go to the primary agent: a subagent
    /// or a summarization request cannot carry a user prompt, and a conversation that is
    /// exiting, errored, or cancelled has no turn left to steer.
    fn conversation_accepts_local_steering(
        &self,
        conversation_id: AIConversationId,
        ctx: &AppContext,
    ) -> bool {
        let Some(conversation) =
            BlocklistAIHistoryModel::as_ref(ctx).conversation(&conversation_id)
        else {
            return false;
        };
        let is_healthy = !matches!(
            conversation.status(),
            ConversationStatus::Error
                | ConversationStatus::TransientError
                | ConversationStatus::Cancelled
        );
        conversation.driver().owns_turn_lifecycle()
            && !conversation.has_active_subagent()
            && !conversation.is_summarizing()
            && is_healthy
    }

    /// Takes the queued row that should ride along with the request being built (see
    /// [`QueuedQueryModel::next_row_for_request`]) and updates its response attribution.
    ///
    /// `is_turn_continuation` says whether the request continues the current turn for the
    /// primary agent (a tool-result follow-up or an event injection), which is the only kind
    /// of request a local steering row may join.
    fn steer_head_prompt_for_request(
        &mut self,
        conversation_id: AIConversationId,
        task_id: &TaskId,
        is_turn_continuation: bool,
        ctx: &mut ModelContext<Self>,
    ) -> Option<AIAgentInput> {
        let request_row = QueuedQueryModel::as_ref(ctx).next_row_for_request(conversation_id)?;
        if matches!(request_row, RequestRow::LocalSteering(_))
            && (!is_turn_continuation
                || !self.conversation_accepts_local_steering(conversation_id, ctx))
        {
            return None;
        }
        let row = request_row.row().clone();
        // A prompt an agent hook asked for starts a turn of its own, through `send_query`, so
        // it runs the prompt hooks and gets a turn id; it is never folded into a running turn.
        if row.origin() == QueuedQueryOrigin::HookFollowUp {
            return None;
        }
        let query_id = row.id();
        let prompt_attachments = QueuedQueryModel::as_ref(ctx)
            .attachments_for(conversation_id, query_id)
            .to_vec();

        let input = input_for_query(
            row.text().to_owned(),
            task_id,
            conversation_id,
            None,
            UserQueryMode::Normal,
            None,
            HashMap::new(),
            prompt_attachments,
            self.context_model.as_ref(ctx),
            self.active_session.as_ref(ctx),
            ctx,
        );

        QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
            queue.remove_fired_row(conversation_id, query_id, ctx);
        });
        log::info!(
            "event=steered_prompt_included conversation_id={conversation_id} query_id={query_id:?}"
        );

        Some(input)
    }

    /// A local steering row normally rides along with the turn's next request. When the
    /// conversation is already idle (e.g. waiting for events) no such request is coming, so
    /// start one for the row now.
    fn maybe_dispatch_idle_local_steering_row(
        &mut self,
        conversation_id: AIConversationId,
        query_id: QueuedQueryId,
        ctx: &mut ModelContext<Self>,
    ) {
        let owns_conversation = BlocklistAIHistoryModel::as_ref(ctx)
            .all_live_conversations_for_terminal_surface(self.terminal_surface_id)
            .any(|conversation| conversation.id() == conversation_id);
        if owns_conversation && self.can_dispatch_queued_warp_agent_prompt(conversation_id, ctx) {
            self.dispatch_queued_warp_agent_prompt(conversation_id, Some(query_id), ctx);
        }
    }

    fn send_follow_up_for_conversation(
        &mut self,
        conversation_id: AIConversationId,
        trigger: FollowUpTrigger,
        ctx: &mut ModelContext<Self>,
    ) {
        if self
            .in_flight_response_streams
            .has_active_stream_for_conversation(conversation_id, ctx)
        {
            return;
        }

        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            history.mark_active_conversation_id(conversation_id, self.terminal_surface_id, ctx);
        });

        if !FeatureFlag::AgentView.is_enabled() && trigger == FollowUpTrigger::Auto {
            // If `AgentView` is enabled, the conversation is guaranteed to be active while the
            // conversation is in-progress and thus while actions are executing/finishing.
            self.context_model.update(ctx, |context_model, ctx| {
                context_model.set_pending_query_state_for_existing_conversation(
                    conversation_id,
                    AgentViewEntryOrigin::AutoFollowUp,
                    ctx,
                );
            });
        }

        let finished_results = self.action_model.update(ctx, |action_model, _| {
            action_model.drain_finished_action_results(conversation_id)
        });
        let root_task_id = BlocklistAIHistoryModel::as_ref(ctx)
            .conversation(&conversation_id)
            .map(|conversation| conversation.get_root_task_id().clone());
        let will_trigger_server_subagent = finished_results
            .iter()
            .any(|r| r.result.triggers_server_subagent());
        let is_turn_continuation = !finished_results.is_empty() && !will_trigger_server_subagent;
        let steered_input = root_task_id.as_ref().and_then(|task_id| {
            self.steer_head_prompt_for_request(conversation_id, task_id, is_turn_continuation, ctx)
        });
        if finished_results.is_empty() && steered_input.is_none() {
            return;
        }

        let context = input_context_for_request(
            false,
            self.context_model.as_ref(ctx),
            self.active_session.as_ref(ctx),
            Some(conversation_id),
            vec![],
            ctx,
        );
        let mut request_input = RequestInput::for_actions_results(
            finished_results,
            context,
            &self.active_session,
            self.get_current_response_initiator(),
            conversation_id,
            self.terminal_surface_id,
            ctx,
        );

        let is_queued_prompt = steered_input.is_some();
        if let (Some(steered_input), Some(root_task_id)) = (steered_input, root_task_id) {
            request_input
                .input_messages
                .push((root_task_id, vec![steered_input]));
        }

        let _ = self.send_request_input(
            request_input,
            None,
            /*default_to_follow_up_on_success*/ false,
            RecoveryBudget::fresh(),
            is_queued_prompt,
            ctx,
        );

        self.pending_passive_follow_ups.remove(&conversation_id);
    }

    /// 当 conversation 的 live action 完成时,如果该 conversation 之前有 BYOP 请求因
    /// readiness 报 PendingToolResults 被暂存,优先重发该请求(以便用户的原始 prompt 不被丢失),
    /// 并把 action 完成产出的 finished_action_results 合入同一个 RequestInput,避免发出两次请求。
    /// 返回 true 表示已消费 pending 请求并尝试发送;false 表示没有 pending 请求需要 flush。
    fn flush_pending_byop_request_after_finished_action(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let Some(pending) = self.pending_byop_requests.remove(&conversation_id) else {
            return false;
        };
        let PendingByopRequest {
            mut request_input,
            query_metadata,
            default_to_follow_up_on_success,
            recovery,
            is_queued_prompt,
        } = pending;

        let finished_results = self.action_model.update(ctx, |action_model, _| {
            action_model.drain_finished_action_results(conversation_id)
        });
        if !finished_results.is_empty() {
            let context = input_context_for_request(
                false,
                self.context_model.as_ref(ctx),
                self.active_session.as_ref(ctx),
                Some(conversation_id),
                vec![],
                ctx,
            );
            for result in finished_results {
                request_input.input_messages.push((
                    result.task_id.clone(),
                    vec![AIAgentInput::ActionResult {
                        result,
                        context: context.clone(),
                    }],
                ));
            }
        }

        log::debug!(
            "[byop-readiness] flushing pending BYOP request after finished action \
             conversation_id={conversation_id:?}"
        );
        if let Err(e) = self.send_request_input(
            request_input,
            query_metadata,
            default_to_follow_up_on_success,
            recovery,
            is_queued_prompt,
            ctx,
        ) {
            // 二次失败时不再循环排队:若仍报 Pending,Err 已被 send_request_input 内部重新
            // 写入 pending_byop_requests;若是其它错误则按 controller 已有路径处理。
            if e.downcast_ref::<PendingByopToolResultsError>().is_none() {
                log::error!("[byop-readiness] failed to flush pending BYOP request: {e:?}");
            }
        }
        true
    }

    /// Whether the BYOP request `request_params` would come near the model's window (see
    /// [`crate::ai::byop_compaction::overflow::needs_auto_compaction`]), going by a rough count of
    /// the request as it will be sent, so that gateways that report no usage are covered too, and
    /// whether its history has anything left to summarize.
    ///
    /// A qualifying trigger first trims oversized tool outputs. When trimming relieves the
    /// pressure, the request goes out without a summary; otherwise the caller summarizes.
    fn should_compact_before_sending(
        &mut self,
        request_params: &mut api::RequestParams,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        if request_params.input.iter().any(|input| {
            matches!(input, AIAgentInput::SummarizeConversation { .. })
                || input.is_passive_request()
        }) {
            return false;
        }
        let Some(limit) = request_params.compaction_limit else {
            return false;
        };
        let cfg = request_params.compaction_config.clone().unwrap_or_default();
        if !cfg.auto {
            return false;
        }
        let Some(mut tokens) =
            crate::ai::agent_providers::estimate_byop_request_tokens(ctx, request_params)
        else {
            return false;
        };
        if crate::ai::byop_compaction::overflow::decide(&cfg, limit, tokens, None)
            == crate::ai::byop_compaction::overflow::CompactionDecision::None
        {
            return false;
        }

        // A compaction trigger qualifies: trim oversized tool outputs first. This is the only
        // point where history is rewritten before the summary decision.
        if cfg.prune {
            let conversation_id = request_params.byop_conversation_id;
            if let Some(conversation_id) = conversation_id {
                let mut trimmed = 0;
                BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, _ctx| {
                    if let Some(convo) = history_model.conversation_mut(&conversation_id) {
                        trimmed = crate::ai::byop_compaction::commit::prune_now(convo, &cfg);
                        request_params.compaction_state = Some(convo.compaction_state.clone());
                    }
                });
                if trimmed > 0
                    && let Some(after) = crate::ai::agent_providers::estimate_byop_request_tokens(
                        ctx,
                        request_params,
                    )
                {
                    let before_trim = tokens;
                    tokens = after;
                    match crate::ai::byop_compaction::overflow::decide(
                        &cfg,
                        limit,
                        before_trim,
                        Some(after),
                    ) {
                        crate::ai::byop_compaction::overflow::CompactionDecision::TrimRelieved => {
                            log::info!(
                                "[byop-compaction] trimming {trimmed} tool output(s) relieved \
                                 the pressure (now ~{tokens} tokens), skipping the summary"
                            );
                            return false;
                        }
                        crate::ai::byop_compaction::overflow::CompactionDecision::None => {
                            return false;
                        }
                        crate::ai::byop_compaction::overflow::CompactionDecision::Summarize => {}
                    }
                }
            }
        }

        if !crate::ai::agent_providers::chat_stream::has_summarizable_history(request_params) {
            log::info!(
                "[byop-compaction] request of ~{tokens} tokens is over the threshold, but there \
                 is nothing left to summarize"
            );
            return false;
        }
        log::info!(
            "[byop-compaction] request of ~{tokens} tokens is over the threshold {} \
             (window {}): summarizing first",
            crate::ai::byop_compaction::overflow::auto_compaction_threshold(&cfg, limit),
            limit.context
        );
        true
    }

    /// Sends an automatic summary request for `conversation_id`, as `/compact` would but without
    /// touching the input buffer or the selected conversation.
    fn send_byop_compaction(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<(AIConversationId, ResponseStreamId)> {
        let Some(conversation) =
            BlocklistAIHistoryModel::as_ref(ctx).conversation(&conversation_id)
        else {
            return Err(anyhow!("conversation {conversation_id:?} not found"));
        };
        let root_task_id = conversation.get_root_task_id().clone();
        let context = input_context_for_request(
            false,
            self.context_model.as_ref(ctx),
            self.active_session.as_ref(ctx),
            Some(conversation_id),
            vec![],
            ctx,
        );
        let request_input = RequestInput::for_task(
            vec![AIAgentInput::SummarizeConversation {
                prompt: None,
                context,
                overflow: true,
            }],
            root_task_id,
            &self.active_session,
            self.get_current_response_initiator(),
            conversation_id,
            self.terminal_surface_id,
            ctx,
        );
        self.send_request_input(
            request_input,
            None,
            /*default_to_follow_up_on_success*/ false,
            RecoveryBudget::fresh().without_resume(),
            /*is_queued_prompt*/ true,
            ctx,
        )
    }

    /// Queue the one retry that follows a confirmed context-window overflow. When the summary
    /// stream ends, the conversation resumes from the compacted history instead of repeating the
    /// request that did not fit.
    fn queue_overflow_retry(
        &mut self,
        conversation_id: AIConversationId,
        summary_stream_id: ResponseStreamId,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(conversation) =
            BlocklistAIHistoryModel::as_ref(ctx).conversation(&conversation_id)
        else {
            return;
        };
        let root_task_id = conversation.get_root_task_id().clone();
        let context = input_context_for_request(
            false,
            self.context_model.as_ref(ctx),
            self.active_session.as_ref(ctx),
            Some(conversation_id),
            vec![],
            ctx,
        );
        let request_input = RequestInput::for_task(
            vec![AIAgentInput::ResumeConversation { context }],
            root_task_id,
            &self.active_session,
            self.get_current_response_initiator(),
            conversation_id,
            self.terminal_surface_id,
            ctx,
        );
        self.byop_requests_awaiting_compaction.insert(
            conversation_id,
            (
                summary_stream_id,
                PendingByopRequest {
                    request_input,
                    query_metadata: None,
                    default_to_follow_up_on_success: false,
                    recovery: RecoveryBudget::fresh().without_resume(),
                    is_queued_prompt: true,
                },
            ),
        );
    }

    /// Sends the request held back for the summary stream `stream_id`, now that it has ended,
    /// or drops it when that stream was cancelled. A summary that failed leaves the history as
    /// it was, and the request then goes out unchanged.
    fn send_request_awaiting_compaction(
        &mut self,
        conversation_id: AIConversationId,
        stream_id: &ResponseStreamId,
        was_cancelled: bool,
        ctx: &mut ModelContext<Self>,
    ) {
        if !self
            .byop_requests_awaiting_compaction
            .get(&conversation_id)
            .is_some_and(|(summary_stream_id, _)| summary_stream_id == stream_id)
        {
            return;
        }
        let Some((_, pending)) = self
            .byop_requests_awaiting_compaction
            .remove(&conversation_id)
        else {
            return;
        };
        if was_cancelled {
            log::info!(
                "[byop-compaction] summary cancelled: the request waiting for it is not sent \
                 conversation_id={conversation_id:?}"
            );
            return;
        }
        let PendingByopRequest {
            request_input,
            query_metadata,
            default_to_follow_up_on_success,
            recovery,
            is_queued_prompt,
        } = pending;
        self.byop_compaction_resends.insert(conversation_id);
        if let Err(e) = self.send_request_input(
            request_input,
            query_metadata,
            default_to_follow_up_on_success,
            recovery,
            is_queued_prompt,
            ctx,
        ) && e.downcast_ref::<PendingByopToolResultsError>().is_none()
        {
            log::error!("[byop-compaction] failed to send the request after the summary: {e:?}");
        }
        self.byop_compaction_resends.remove(&conversation_id);
    }

    /// Resumes the conversation with a request that is not itself recovering another, so it
    /// starts with a full recovery budget. Automatic resumes go through
    /// [`Self::resume_conversation_with_recovery_budget`] instead, to inherit the failed
    /// request's remaining budget.
    pub fn resume_conversation(
        &mut self,
        conversation_id: AIConversationId,
        additional_context: Vec<AIAgentContext>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.resume_conversation_with_recovery_budget(
            conversation_id,
            RecoveryBudget::fresh(),
            /*is_auto_resume_after_error*/ false,
            additional_context,
            ctx,
        );
    }

    /// Resumes the conversation with `recovery` as the new request's retry/resume budget.
    ///
    /// An automatic resume passes the failed request's remaining budget so the recovery
    /// chain stays bounded; see [`RecoveryBudget`].
    fn resume_conversation_with_recovery_budget(
        &mut self,
        conversation_id: AIConversationId,
        recovery: RecoveryBudget,
        is_auto_resume_after_error: bool,
        additional_context: Vec<AIAgentContext>,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(conversation) =
            BlocklistAIHistoryModel::as_ref(ctx).conversation(&conversation_id)
        else {
            report_error!(
                "Tried to resume non-existent conversation",
                extra: { "conversation_id" => ?conversation_id }
            );
            return;
        };
        let task_id = {
            let terminal_model = self.terminal_model.lock();
            let active_block = terminal_model.block_list().active_block();
            if let Some(agent_interaction_metadata) = active_block
                .agent_interaction_metadata()
                .filter(|metadata| {
                    metadata.conversation_id() == &conversation_id && metadata.is_agent_in_control()
                })
            {
                agent_interaction_metadata
                    .subagent_task_id()
                    .cloned()
                    .unwrap_or_else(|| conversation.get_root_task_id().clone())
            } else {
                conversation.get_root_task_id().clone()
            }
        };

        let context = input_context_for_request(
            false,
            self.context_model.as_ref(ctx),
            self.active_session.as_ref(ctx),
            Some(conversation_id),
            additional_context,
            ctx,
        );

        let inputs = vec![AIAgentInput::ResumeConversation { context }];
        let metadata = if is_auto_resume_after_error {
            Some(RequestMetadata {
                is_autodetected_user_query: false,
                entrypoint: EntrypointType::ResumeConversation,
                is_auto_resume_after_error: true,
            })
        } else {
            None
        };
        let root_task_id = Some(task_id.clone());
        let steered_input = root_task_id.as_ref().and_then(|root_task_id| {
            self.steer_head_prompt_for_request(conversation_id, root_task_id, true, ctx)
        });
        let is_queued_prompt = steered_input.is_some();

        let mut request_input = RequestInput::for_task(
            inputs,
            task_id,
            &self.active_session,
            self.get_current_response_initiator(),
            conversation_id,
            self.terminal_surface_id,
            ctx,
        );
        if let (Some(steered_input), Some(root_task_id)) = (steered_input, root_task_id) {
            request_input
                .input_messages
                .push((root_task_id, vec![steered_input]));
        }
        let _ = self.send_request_input(
            request_input,
            metadata,
            /*default_to_follow_up_on_success*/ true,
            recovery,
            is_queued_prompt,
            ctx,
        );
    }

    pub fn send_passive_code_diff_request(
        &mut self,
        query: String,
        block_id: &BlockId,
        file_contexts: Vec<FileContext>,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<(AIConversationId, ResponseStreamId)> {
        let mut input_context = file_contexts
            .into_iter()
            .map(AIAgentContext::File)
            .collect_vec();
        if let Some(block_context) = self
            .context_model
            .as_ref(ctx)
            .transform_block_to_context(block_id, false)
        {
            input_context.push(block_context);
        }

        let new_conversation = self.start_new_conversation_for_request(ctx);
        self.send_request_input(
            RequestInput::for_task(
                vec![AIAgentInput::AutoCodeDiffQuery {
                    query,
                    context: input_context.into(),
                }],
                new_conversation.get_root_task_id().clone(),
                &self.active_session,
                self.get_current_response_initiator(),
                new_conversation.id(),
                self.terminal_surface_id,
                ctx,
            ),
            Some(RequestMetadata {
                is_autodetected_user_query: false,
                entrypoint: EntrypointType::PromptSuggestion {
                    is_static: false,
                    is_coding: true,
                },
                is_auto_resume_after_error: false,
            }),
            /*default_to_follow_up_on_success*/ false,
            RecoveryBudget::fresh(),
            /*is_queued_prompt*/ false,
            ctx,
        )
    }

    /// Builds request params for an out-of-band passive suggestions request.
    ///
    /// This reads conversation state read-only and does NOT create exchanges,
    /// register response streams, or modify conversation status. The caller
    /// is responsible for spawning the API call and handling the response.
    ///
    /// If `followup_conversation_id` is provided, the conversation's task context
    /// and server token are included so the server can use prior context.
    /// Otherwise, a new conversation is created to anchor the request.
    /// Builds request params for an out-of-band passive suggestions request.
    ///
    /// This is read-only and does NOT create exchanges, register response
    /// streams, or modify conversation history. The caller is responsible for
    /// spawning the API call and handling the response.
    ///
    /// If `followup_conversation_id` is provided, the conversation's task
    /// context and server token are included so the server can use prior
    /// context. Otherwise a fresh, ephemeral conversation ID is generated
    /// without touching the history model.
    pub fn build_passive_suggestions_request_params(
        &self,
        followup_conversation_id: Option<AIConversationId>,
        trigger: PassiveSuggestionTrigger,
        supported_tools: Vec<ToolType>,
        ctx: &ModelContext<Self>,
    ) -> anyhow::Result<(AIConversationId, api::RequestParams)> {
        let history_model = BlocklistAIHistoryModel::as_ref(ctx);

        // Resolve conversation state. For follow-ups we read from history;
        // for new triggers we generate a fresh ID without persisting anything.
        let (conversation_id, task_id, conversation_data) = if let Some(conversation_id) =
            followup_conversation_id
        {
            let Some(conversation) = history_model.conversation(&conversation_id) else {
                return Err(anyhow!(
                    "Tried to build passive suggestions request params for non-existent conversation with ID {conversation_id:?}"
                ));
            };
            let task_id = conversation.get_root_task_id().clone();
            let conversation_data = api::ConversationData {
                id: conversation_id,
                tasks: conversation.compute_active_tasks(),
                server_conversation_token: conversation.server_conversation_token().cloned(),
                forked_from_conversation_token: conversation
                    .forked_from_server_conversation_token()
                    .cloned(),
                ambient_agent_task_id: self.ambient_agent_task_id,
                existing_suggestions: None,
            };
            (conversation_id, task_id, conversation_data)
        } else if !matches!(
            trigger,
            PassiveSuggestionTrigger::AgentResponseCompleted { .. }
        ) {
            // Generate a fresh, ephemeral conversation ID without mutating history.
            let conversation_id = AIConversationId::new();
            let task_id = TaskId::new(uuid::Uuid::new_v4().to_string());
            let conversation_data = api::ConversationData {
                id: conversation_id,
                tasks: vec![],
                server_conversation_token: None,
                forked_from_conversation_token: None,
                ambient_agent_task_id: self.ambient_agent_task_id,
                existing_suggestions: None,
            };
            (conversation_id, task_id, conversation_data)
        } else {
            return Err(anyhow!(
                "Tried to use agent response completed trigger to generate passive suggestions without a conversation ID"
            ));
        };

        let inputs = vec![AIAgentInput::TriggerPassiveSuggestion {
            context: input_context_for_request(
                false,
                self.context_model.as_ref(ctx),
                self.active_session.as_ref(ctx),
                Some(conversation_id),
                vec![],
                ctx,
            ),
            attachments: vec![],
            trigger: trigger.clone(),
        }];

        let request_input = RequestInput::for_task(
            inputs,
            task_id,
            &self.active_session,
            self.get_current_response_initiator(),
            conversation_id,
            self.terminal_surface_id,
            ctx,
        )
        .with_supported_tools(supported_tools);

        let metadata = Some(RequestMetadata {
            is_autodetected_user_query: false,
            entrypoint: EntrypointType::TriggerPassiveSuggestion {
                trigger: Some((&trigger).into()),
            },
            is_auto_resume_after_error: false,
        });

        let request_params = api::RequestParams::new(
            Some(self.terminal_surface_id),
            SessionContext::from_session(self.active_session.as_ref(ctx), ctx),
            &request_input,
            conversation_data,
            metadata,
            ctx,
        );

        Ok((conversation_id, request_params))
    }

    pub fn send_unit_test_suggestions_request(
        &mut self,
        block_output: String,
        trigger: PassiveSuggestionTrigger,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<(AIConversationId, ResponseStreamId)> {
        let attachments = vec![AIAgentAttachment::PlainText(block_output.to_string())];
        let trigger_type = (&trigger).into();
        let inputs = vec![AIAgentInput::TriggerPassiveSuggestion {
            context: input_context_for_request(
                false,
                self.context_model.as_ref(ctx),
                self.active_session.as_ref(ctx),
                None,
                vec![],
                ctx,
            ),
            attachments,
            trigger,
        }];

        let new_conversation = self.start_new_conversation_for_request(ctx);
        self.send_request_input(
            RequestInput::for_task(
                inputs,
                new_conversation.get_root_task_id().clone(),
                &self.active_session,
                self.get_current_response_initiator(),
                new_conversation.id(),
                self.terminal_surface_id,
                ctx,
            ),
            Some(RequestMetadata {
                is_autodetected_user_query: false,
                entrypoint: EntrypointType::TriggerPassiveSuggestion {
                    trigger: Some(trigger_type),
                },
                is_auto_resume_after_error: false,
            }),
            /*default_to_follow_up_on_success*/ false,
            RecoveryBudget::fresh(),
            /*is_queued_prompt*/ false,
            ctx,
        )
    }

    /// Set the ID of the ambient agent task which owns this controller and its backing session.
    pub fn set_ambient_agent_task_id(
        &mut self,
        id: Option<AmbientAgentTaskId>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.ambient_agent_task_id = id;
        self.action_model.update(ctx, |action_model, ctx| {
            action_model.set_ambient_agent_task_id(id, ctx);
        });
    }

    /// Set the per-session directory for downloading file attachments.
    pub fn set_attachments_download_dir(&mut self, dir: std::path::PathBuf) {
        self.attachments_download_dir = Some(dir);
    }

    fn start_new_conversation_for_request<'a>(
        &self,
        ctx: &'a mut ModelContext<Self>,
    ) -> &'a AIConversation {
        let is_autoexecute_override = self
            .context_model
            .as_ref(ctx)
            .pending_query_autoexecute_override(ctx)
            .is_autoexecute_any_action();
        let history_model = BlocklistAIHistoryModel::handle(ctx);
        let id = history_model.update(ctx, |history_model, ctx| {
            // We don't mark passive conversations as "the active conversation" (at least when they first appear).
            history_model.start_new_conversation(
                self.terminal_surface_id,
                is_autoexecute_override,
                false,
                ctx,
            )
        });
        history_model
            .as_ref(ctx)
            .conversation(&id)
            .expect("Conversation exists- was just created.")
    }

    fn conversation_snapshot_for_request(
        &self,
        request_input: &RequestInput,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<RequestConversationSnapshot> {
        let history_model = BlocklistAIHistoryModel::handle(ctx);
        let Some(conversation) = history_model
            .as_ref(ctx)
            .conversation(&request_input.conversation_id)
        else {
            return Err(anyhow!(
                "Tried to send request for non-existent conversation with ID {:?}",
                request_input.conversation_id
            ));
        };

        let active_tasks = conversation.compute_active_tasks();
        let conversation_id = conversation.id();
        let conversation_data = api::ConversationData {
            id: conversation_id,
            tasks: active_tasks,
            server_conversation_token: conversation.server_conversation_token().cloned(),
            forked_from_conversation_token: conversation
                .forked_from_server_conversation_token()
                .cloned(),
            ambient_agent_task_id: self.ambient_agent_task_id,
            existing_suggestions: history_model
                .as_ref(ctx)
                .existing_suggestions_for_conversation(conversation_id)
                .cloned(),
        };

        Ok(RequestConversationSnapshot {
            conversation_data,
            parent_agent_id: conversation.parent_agent_id().map(str::to_string),
            agent_name: conversation.agent_name().map(str::to_string),
        })
    }

    fn build_request_params_for_input(
        &self,
        request_input: &RequestInput,
        conversation_data: api::ConversationData,
        query_metadata: Option<RequestMetadata>,
        parent_agent_id: Option<String>,
        agent_name: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) -> api::RequestParams {
        let history_model = BlocklistAIHistoryModel::handle(ctx);
        let conversation_id = conversation_data.id;
        let mut request_params = api::RequestParams::new(
            Some(self.terminal_surface_id),
            SessionContext::from_session(self.active_session.as_ref(ctx), ctx),
            request_input,
            conversation_data,
            query_metadata,
            ctx,
        );
        request_params.parent_agent_id = parent_agent_id;
        request_params.agent_name = agent_name;

        let compaction_cfg = crate::ai::byop_compaction::CompactionConfig::from_settings(ctx);
        // The changing facts of this request go in as an appended context snapshot, never into
        // the system prompt: an unchanged snapshot adds nothing, so the cached prefix survives.
        // Tool-output trimming happens only after a compaction trigger qualifies (see
        // `should_compact_before_sending`), never before every request.
        let runtime_context =
            crate::ai::agent_providers::chat_stream::runtime_context_text(&request_params);
        // The memory of the SSH host goes the same way, as a snapshot of its own: entering
        // or leaving a session, going on to another host, or an edited memory file, appends one
        // message. The tool of this request writes to the host given here, whatever the user
        // does in the terminal until it is called.
        let host = {
            let active_session = self.active_session.as_ref(ctx);
            crate::ssh_profiles::memory::AgentHost::of_terminal(
                &self.terminal_model.lock(),
                active_session.sessions(ctx),
                active_session.session_id(ctx),
            )
        };
        request_params.host_memory = crate::ssh_profiles::memory::host_memory_for_terminal(
            self.terminal_surface_id,
            &host,
            ctx,
        );
        let host_memory =
            crate::ai::agent_providers::chat_stream::host_memory_context_text(&request_params);
        history_model.update(ctx, |history_model, _ctx| {
            if let Some(convo) = history_model.conversation_mut(&conversation_id) {
                let hidden = convo.compaction_state.hidden_message_ids();
                let after_message_id = convo
                    .all_linearized_messages()
                    .into_iter()
                    .rev()
                    .find(|message| !hidden.contains(&message.id))
                    .map(|message| message.id.clone());
                if !runtime_context.is_empty() {
                    convo
                        .compaction_state
                        .record_runtime_context(after_message_id.clone(), runtime_context);
                }
                convo.compaction_state.record_host_memory(
                    after_message_id,
                    host_memory,
                    crate::ai::agent_providers::chat_stream::HOST_MEMORY_ENDED_TEXT,
                );
            }
        });
        if let Some(convo) = history_model.as_ref(ctx).conversation(&conversation_id) {
            request_params.compaction_state = Some(convo.compaction_state.clone());
            request_params.byop_repair_state = convo.byop_repair_state.clone();
        }
        request_params.compaction_limit = crate::ai::agent_providers::byop_model_limit(
            ctx,
            &request_params.model,
            request_params.context_window_limit,
        );
        request_params.compaction_config = Some(compaction_cfg);

        self.populate_lrc_request_params(&mut request_params, conversation_id);
        request_params
    }

    fn populate_lrc_request_params(
        &self,
        request_params: &mut api::RequestParams,
        conversation_id: AIConversationId,
    ) {
        let terminal_model = self.terminal_model.lock();
        let active_block = terminal_model.block_list().active_block();
        let is_lrc_tagged_in = active_block.is_agent_tagged_in();
        let is_matching_lrc_agent = active_block.is_agent_in_control()
            && active_block
                .agent_interaction_metadata()
                .is_some_and(|metadata| metadata.conversation_id() == &conversation_id);
        if !is_lrc_tagged_in && !is_matching_lrc_agent {
            return;
        }

        request_params.lrc_command_id = Some(active_block.id().to_string());
        request_params.lrc_should_spawn_subagent = is_lrc_tagged_in;

        if let Some(running_command) = byop_get_running_command_for_lrc(&terminal_model) {
            request_params.lrc_running_command = Some(running_command.clone());
            let total_inputs = request_params.input.len();
            let mut filled_count = 0usize;
            for input in request_params.input.iter_mut() {
                if let crate::ai::agent::AIAgentInput::UserQuery {
                    running_command: rc_slot @ None,
                    ..
                } = input
                {
                    *rc_slot = Some(running_command.clone());
                    filled_count += 1;
                }
            }
            log::info!(
                "[byop-diag] LRC running_command filled: {filled_count}/{total_inputs} \
                 UserQuery slot(s); should_spawn={} grid_contents_len={} command_len={} is_alt_screen={}",
                request_params.lrc_should_spawn_subagent,
                running_command.grid_contents.len(),
                running_command.command.len(),
                running_command.is_alt_screen_active
            );
        } else {
            log::warn!(
                "[byop-diag] LRC detected but byop_get_running_command_for_lrc \
                 returned None (active_block 状态不符)"
            );
        }
    }

    fn run_byop_request_preflight(
        &mut self,
        request_input: &mut RequestInput,
        conversation_data: &mut api::ConversationData,
        request_params: &mut api::RequestParams,
        query_metadata: Option<RequestMetadata>,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<()> {
        if crate::ai::agent_providers::lookup_byop(ctx, &request_params.model).is_none() {
            self.byop_declined_actions
                .forget_conversation(conversation_data.id);
            return Ok(());
        }

        let readiness_attempt_id = request_params
            .byop_readiness_attempt_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        request_params.byop_readiness_attempt_id = Some(readiness_attempt_id.clone());
        let conversation_id_for_log = conversation_data.id.to_string();
        let mut diagnostics = ReadinessDiagnosticCoalescer::default();

        for iteration in 0..BYOP_PREFLIGHT_MAX_ITERATIONS {
            let removed_persisted = self.remove_persisted_byop_action_results_from_input(
                conversation_data.id,
                request_input,
                ctx,
            );
            if removed_persisted > 0 {
                log::debug!(
                    "[byop-readiness] controller preflight removed {removed_persisted} \
                     already-persisted action result(s) from current input \
                     iteration={iteration}"
                );
                self.rebuild_request_after_byop_preflight(
                    request_input,
                    conversation_data,
                    request_params,
                    query_metadata.clone(),
                    ctx,
                )?;
                request_params.byop_readiness_attempt_id = Some(readiness_attempt_id.clone());
                continue;
            }

            let committed_current_results = self.commit_byop_current_action_results(
                conversation_data.id,
                request_input,
                request_params,
                ctx,
            )?;
            if committed_current_results > 0 {
                log::debug!(
                    "[byop-readiness] controller persisted current action result(s) \
                     progress={committed_current_results} iteration={iteration}"
                );
                self.rebuild_request_after_byop_preflight(
                    request_input,
                    conversation_data,
                    request_params,
                    query_metadata.clone(),
                    ctx,
                )?;
                request_params.byop_readiness_attempt_id = Some(readiness_attempt_id.clone());
                continue;
            }

            let committed_finished_results = self.commit_byop_finished_action_results(
                conversation_data.id,
                request_params,
                ctx,
            )?;
            if committed_finished_results > 0 {
                log::debug!(
                    "[byop-readiness] controller drained finished action result(s) \
                     progress={committed_finished_results} iteration={iteration}"
                );
                self.rebuild_request_after_byop_preflight(
                    request_input,
                    conversation_data,
                    request_params,
                    query_metadata.clone(),
                    ctx,
                )?;
                request_params.byop_readiness_attempt_id = Some(readiness_attempt_id.clone());
                continue;
            }

            let live_tool_calls =
                self.byop_unfinished_live_tool_calls(conversation_data.id, request_params, ctx);
            let report =
                crate::ai::agent_providers::chat_stream::classify_byop_controller_readiness_with_live_tool_calls(
                    request_params,
                    live_tool_calls,
                );
            match report.state {
                crate::ai::byop_readiness::ReadinessState::Ready
                | crate::ai::byop_readiness::ReadinessState::AcceptedHistoryRepair { .. } => {
                    // Every cancelled result of this request is in the history by now.
                    self.byop_declined_actions
                        .forget_conversation(conversation_data.id);
                    return Ok(());
                }
                crate::ai::byop_readiness::ReadinessState::NeedsCancellationCommit {
                    tool_calls,
                } => {
                    let diagnostic_context = ReadinessDiagnosticContext::new(
                        &conversation_id_for_log,
                        &readiness_attempt_id,
                        ReadinessTriggerLayer::ControllerPreflight,
                    )
                    .with_iteration(iteration);
                    diagnostics.log_state(
                        &crate::ai::byop_readiness::ReadinessState::NeedsCancellationCommit {
                            tool_calls: tool_calls.clone(),
                        },
                        &diagnostic_context,
                        ReadinessDiagnosticLevel::Debug,
                    );
                    let progress = self.commit_byop_cancellation_results(
                        conversation_data.id,
                        request_input,
                        &tool_calls,
                        ctx,
                    )?;
                    if progress == 0 {
                        log::error!(
                            "[byop-readiness] controller preflight made no cancellation progress \
                             iteration={iteration} tool_calls={}",
                            tool_calls.len()
                        );
                        diagnostics.finish(&diagnostic_context, ReadinessDiagnosticLevel::Error);
                        return Err(BlockedByopReadinessError::new(
                            ReadinessCategory::NeedsCancellationCommit,
                        )
                        .into());
                    }
                    log::debug!(
                        "[byop-readiness] controller committed cancellation result(s) \
                         progress={progress} iteration={iteration}"
                    );
                    self.rebuild_request_after_byop_preflight(
                        request_input,
                        conversation_data,
                        request_params,
                        query_metadata.clone(),
                        ctx,
                    )?;
                    request_params.byop_readiness_attempt_id = Some(readiness_attempt_id.clone());
                }
                crate::ai::byop_readiness::ReadinessState::PendingToolResults { tool_calls } => {
                    let diagnostic_context = ReadinessDiagnosticContext::new(
                        &conversation_id_for_log,
                        &readiness_attempt_id,
                        ReadinessTriggerLayer::ControllerPreflight,
                    )
                    .with_iteration(iteration);
                    diagnostics.log_state(
                        &crate::ai::byop_readiness::ReadinessState::PendingToolResults {
                            tool_calls: tool_calls.clone(),
                        },
                        &diagnostic_context,
                        ReadinessDiagnosticLevel::Debug,
                    );
                    diagnostics.finish(&diagnostic_context, ReadinessDiagnosticLevel::Debug);
                    return Err(PendingByopToolResultsError::new(tool_calls.len()).into());
                }
                crate::ai::byop_readiness::ReadinessState::MissingResultWithoutRepairSource {
                    tool_calls,
                    reason: crate::ai::byop_readiness::MissingResultReason::NoResult,
                } => {
                    // 用户在工具执行中打断 AI(提交新对话)时,被打断的 tool call 可能因
                    // cancel 竞态 / long-running command future 被 drop(见
                    // action_model/execute/shell_command.rs cancel_execution)而永远不产生
                    // cancelled result,留下"有 tool_call 无 tool_result"的孤立缺口。
                    // 此前这里直接阻断,导致对话彻底卡死(issue #147 / #222)。
                    // 缺失结果的唯一安全语义就是"该调用已被取消",因此为这些确认无结果的
                    // tool call 合成一条 cancellation 占位结果落地历史,使对话自愈。
                    let diagnostic_context = ReadinessDiagnosticContext::new(
                        &conversation_id_for_log,
                        &readiness_attempt_id,
                        ReadinessTriggerLayer::ControllerPreflight,
                    )
                    .with_iteration(iteration);
                    diagnostics.log_state(
                        &crate::ai::byop_readiness::ReadinessState::MissingResultWithoutRepairSource {
                            tool_calls: tool_calls.clone(),
                            reason: crate::ai::byop_readiness::MissingResultReason::NoResult,
                        },
                        &diagnostic_context,
                        ReadinessDiagnosticLevel::Debug,
                    );
                    let progress = self.synthesize_byop_missing_cancellation_results(
                        conversation_data.id,
                        &tool_calls,
                        ctx,
                    )?;
                    if progress == 0 {
                        diagnostics.finish(&diagnostic_context, ReadinessDiagnosticLevel::Error);
                        log::error!(
                            "[byop-readiness] controller preflight could not synthesize \
                             cancellation result for missing tool call(s) \
                             iteration={iteration} tool_calls={} conversation_id={} \
                             request_attempt_id={}",
                            tool_calls.len(),
                            conversation_id_for_log,
                            readiness_attempt_id
                        );
                        return Err(BlockedByopReadinessError::new(
                            ReadinessCategory::MissingResultWithoutRepairSource,
                        )
                        .into());
                    }
                    log::info!(
                        "[byop-readiness] controller synthesized cancellation result(s) for \
                         interrupted tool call(s) progress={progress} iteration={iteration} \
                         conversation_id={conversation_id_for_log}"
                    );
                    self.rebuild_request_after_byop_preflight(
                        request_input,
                        conversation_data,
                        request_params,
                        query_metadata.clone(),
                        ctx,
                    )?;
                    request_params.byop_readiness_attempt_id = Some(readiness_attempt_id.clone());
                }
                state @ (crate::ai::byop_readiness::ReadinessState::DuplicateToolResults {
                    ..
                }
                | crate::ai::byop_readiness::ReadinessState::OrphanToolResult { .. }
                | crate::ai::byop_readiness::ReadinessState::OutOfOrderToolResult { .. }
                | crate::ai::byop_readiness::ReadinessState::MissingResultWithoutRepairSource {
                    ..
                }) => {
                    let category = state.category();
                    let diagnostic_context = ReadinessDiagnosticContext::new(
                        &conversation_id_for_log,
                        &readiness_attempt_id,
                        ReadinessTriggerLayer::ControllerPreflight,
                    )
                    .with_iteration(iteration);
                    diagnostics.log_state(
                        &state,
                        &diagnostic_context,
                        ReadinessDiagnosticLevel::Error,
                    );
                    diagnostics.finish(&diagnostic_context, ReadinessDiagnosticLevel::Error);
                    log::error!(
                        "[byop-readiness] controller blocked request category={category:?} \
                         conversation_id={} trigger_layer=controller_preflight \
                         request_attempt_id={} iteration={iteration}",
                        conversation_id_for_log,
                        readiness_attempt_id
                    );
                    return Err(BlockedByopReadinessError::new(category).into());
                }
            }
        }

        let diagnostic_context = ReadinessDiagnosticContext::new(
            &conversation_id_for_log,
            &readiness_attempt_id,
            ReadinessTriggerLayer::ControllerPreflight,
        );
        diagnostics.log_category(
            ReadinessCategory::ReadinessLoopDidNotConverge,
            &diagnostic_context,
            ReadinessDiagnosticLevel::Error,
        );
        diagnostics.finish(&diagnostic_context, ReadinessDiagnosticLevel::Error);
        log::error!(
            "[byop-readiness] controller preflight did not converge iterations={} \
             conversation_id={} request_attempt_id={}",
            BYOP_PREFLIGHT_MAX_ITERATIONS,
            conversation_id_for_log,
            readiness_attempt_id
        );
        Err(BlockedByopReadinessError::new(ReadinessCategory::ReadinessLoopDidNotConverge).into())
    }

    fn rebuild_request_after_byop_preflight(
        &self,
        request_input: &RequestInput,
        conversation_data: &mut api::ConversationData,
        request_params: &mut api::RequestParams,
        query_metadata: Option<RequestMetadata>,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<()> {
        let snapshot = self.conversation_snapshot_for_request(request_input, ctx)?;
        *conversation_data = snapshot.conversation_data.clone();
        *request_params = self.build_request_params_for_input(
            request_input,
            snapshot.conversation_data,
            query_metadata,
            snapshot.parent_agent_id,
            snapshot.agent_name,
            ctx,
        );
        Ok(())
    }

    fn remove_persisted_byop_action_results_from_input(
        &self,
        conversation_id: AIConversationId,
        request_input: &mut RequestInput,
        ctx: &mut ModelContext<Self>,
    ) -> usize {
        let keys = request_input
            .all_inputs()
            .filter_map(|input| {
                let AIAgentInput::ActionResult { result, .. } = input else {
                    return None;
                };
                let task_id = result.task_id.to_string();
                let tool_call_id = result.id.to_string();
                self.has_persisted_tool_result(conversation_id, &task_id, &tool_call_id, ctx)
                    .then_some((task_id, tool_call_id))
            })
            .collect::<HashSet<_>>();
        request_input.remove_action_results_by_tool_call_id(&keys)
    }

    fn commit_byop_current_action_results(
        &self,
        conversation_id: AIConversationId,
        request_input: &mut RequestInput,
        request_params: &api::RequestParams,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<usize> {
        let visible_tool_calls = Self::visible_byop_tool_result_keys(request_params);
        let results = request_input
            .all_inputs()
            .filter_map(|input| {
                let AIAgentInput::ActionResult { result, .. } = input else {
                    return None;
                };
                if result.result.is_cancelled() {
                    return None;
                }
                visible_tool_calls
                    .contains(&(result.task_id.to_string(), result.id.to_string()))
                    .then(|| result.clone())
            })
            .collect_vec();
        let keys_to_remove = Self::action_result_keys(&results);
        let appended = self.append_byop_action_result_messages(conversation_id, &results, ctx)?;
        let removed = request_input.remove_action_results_by_tool_call_id(&keys_to_remove);
        Ok(appended + removed)
    }

    fn commit_byop_finished_action_results(
        &self,
        conversation_id: AIConversationId,
        request_params: &api::RequestParams,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<usize> {
        let visible_tool_calls = Self::visible_byop_tool_result_keys(request_params);
        let results = self
            .action_model
            .as_ref(ctx)
            .finished_action_results_matching(conversation_id, &visible_tool_calls);
        let keys_to_remove = Self::action_result_keys(&results);
        let appended = self.append_byop_action_result_messages(conversation_id, &results, ctx)?;
        let removed = self.action_model.update(ctx, |action_model, _| {
            action_model.remove_finished_action_results_matching(conversation_id, &keys_to_remove)
        });
        Ok(appended + removed)
    }

    fn append_byop_action_result_messages(
        &self,
        conversation_id: AIConversationId,
        results: &[AIAgentActionResult],
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<usize> {
        let request_id = format!("byop-preflight:{}", uuid::Uuid::new_v4());
        let mut grouped_messages: HashMap<TaskId, Vec<warp_multi_agent_api::Message>> =
            HashMap::new();
        for result in results {
            let task_id = result.task_id.to_string();
            let tool_call_id = result.id.to_string();
            if self.has_persisted_tool_result(conversation_id, &task_id, &tool_call_id, ctx) {
                continue;
            }
            grouped_messages
                .entry(result.task_id.clone())
                .or_default()
                .push(Self::byop_action_result_message(
                    &request_id,
                    result,
                    self.byop_declined_actions
                        .contains(conversation_id, &result.id),
                ));
        }

        let mut appended = 0;
        for (task_id, messages) in grouped_messages {
            appended +=
                BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
                    history_model.append_byop_preflight_messages_to_task(
                        conversation_id,
                        task_id,
                        messages,
                        ctx,
                    )
                })?;
        }
        Ok(appended)
    }

    fn byop_unfinished_live_tool_calls(
        &self,
        conversation_id: AIConversationId,
        request_params: &api::RequestParams,
        ctx: &mut ModelContext<Self>,
    ) -> Vec<crate::ai::byop_readiness::LiveToolCall> {
        use crate::ai::agent::task::helper::{ToolCallExt, ToolExt};

        request_params
            .tasks
            .iter()
            .flat_map(|task| task.messages.iter())
            .filter_map(|msg| {
                let message::Message::ToolCall(tool_call) = msg.message.as_ref()? else {
                    return None;
                };
                if tool_call.subagent().is_some()
                    || !self
                        .action_model
                        .as_ref(ctx)
                        .has_unfinished_action_for_tool_call(
                            conversation_id,
                            &msg.task_id,
                            &tool_call.tool_call_id,
                            ctx,
                        )
                {
                    return None;
                }
                Some(crate::ai::byop_readiness::LiveToolCall::new(
                    crate::ai::byop_readiness::ToolCallRef::new(
                        crate::ai::byop_readiness::ToolCallKey::new(
                            &msg.task_id,
                            &msg.id,
                            &tool_call.tool_call_id,
                        ),
                        crate::ai::byop_readiness::RedactedToolKind::new(
                            tool_call
                                .tool
                                .as_ref()
                                .map(|tool| tool.name())
                                .unwrap_or("unknown"),
                        ),
                    ),
                    crate::ai::byop_readiness::LiveToolCallState::Running,
                ))
            })
            .collect()
    }

    fn visible_byop_tool_result_keys(
        request_params: &api::RequestParams,
    ) -> HashSet<(String, String)> {
        use crate::ai::agent::task::helper::ToolCallExt;

        request_params
            .tasks
            .iter()
            .flat_map(|task| task.messages.iter())
            .filter_map(|msg| {
                let message::Message::ToolCall(tool_call) = msg.message.as_ref()? else {
                    return None;
                };
                if tool_call.subagent().is_some() {
                    return None;
                }
                Some((msg.task_id.clone(), tool_call.tool_call_id.clone()))
            })
            .collect()
    }

    fn action_result_keys(results: &[AIAgentActionResult]) -> HashSet<(String, String)> {
        results
            .iter()
            .map(|result| (result.task_id.to_string(), result.id.to_string()))
            .collect()
    }

    fn commit_byop_cancellation_results(
        &self,
        conversation_id: AIConversationId,
        request_input: &mut RequestInput,
        tool_calls: &[crate::ai::byop_readiness::ToolCallRef],
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<usize> {
        // `ToolCallKey` 是三元组(task_id + assistant_tool_call_message_id + tool_call_id),
        // 但 BYOP `AIAgentActionResult` 与持久化的 `ToolCallResult` 协议层只携带 (task_id, tool_call_id),
        // 没有显式的 assistant_tool_call_message_id 反向引用。为了对齐 readiness 模块的 ToolCallKey
        // 语义,这里用 (task_id, tool_call_id) 作为外层匹配键,同时记录 readiness 期望的
        // assistant_tool_call_message_id 集合;在协议假设(同 conversation 内 tool_call_id 唯一)
        // 被打破时只记 warn 而不阻断,避免因边界场景导致用户流程卡死。
        let mut wanted: HashMap<(String, String), HashSet<String>> = HashMap::new();
        for tool_call in tool_calls {
            wanted
                .entry((
                    tool_call.key.task_id.clone(),
                    tool_call.key.tool_call_id.clone(),
                ))
                .or_default()
                .insert(tool_call.key.assistant_tool_call_message_id.clone());
        }
        for ((task_id, tool_call_id), assistant_message_ids) in &wanted {
            if assistant_message_ids.len() > 1 {
                log::warn!(
                    "[byop-readiness] commit_byop_cancellation_results saw duplicate tool_call_id \
                     across multiple assistant messages task_id={task_id} \
                     tool_call_id={tool_call_id} assistant_message_id_count={}",
                    assistant_message_ids.len()
                );
            }
        }
        let request_id = format!("byop-preflight:{}", uuid::Uuid::new_v4());
        let mut grouped_messages: HashMap<TaskId, Vec<warp_multi_agent_api::Message>> =
            HashMap::new();
        let mut keys_to_remove = HashSet::new();
        // 已经被持久化过的 cancellation result 也算"有进展",
        // 否则当 readiness 仍报 NeedsCancellationCommit 但 request_input 中已无对应 entry 时,
        // 会被错误判定为零进展而阻断;实际上下一轮 readiness 会自然 converge。
        let mut already_persisted = 0usize;

        for input in request_input.all_inputs() {
            let AIAgentInput::ActionResult { result, .. } = input else {
                continue;
            };
            if !result.result.is_cancelled() {
                continue;
            }

            let task_id = result.task_id.to_string();
            let tool_call_id = result.id.to_string();
            let key = (task_id.clone(), tool_call_id.clone());
            if !wanted.contains_key(&key) {
                continue;
            }

            keys_to_remove.insert(key.clone());
            if self.has_persisted_tool_result(conversation_id, &task_id, &tool_call_id, ctx) {
                already_persisted += 1;
                continue;
            }

            grouped_messages
                .entry(result.task_id.clone())
                .or_default()
                .push(Self::byop_action_result_message(
                    &request_id,
                    result,
                    self.byop_declined_actions
                        .contains(conversation_id, &result.id),
                ));
        }

        let mut appended = 0;
        for (task_id, messages) in grouped_messages {
            appended +=
                BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
                    history_model.append_byop_preflight_messages_to_task(
                        conversation_id,
                        task_id,
                        messages,
                        ctx,
                    )
                })?;
        }

        let removed = request_input.remove_action_results_by_tool_call_id(&keys_to_remove);
        Ok(appended + removed + already_persisted)
    }

    /// 为被用户打断、确认已无任何结果(既无 running action 也无 finished/persisted result)的
    /// tool call 合成一条 cancellation 占位 `ToolCallResult` 落地历史。
    ///
    /// 仅在 readiness 判定为 `MissingResultWithoutRepairSource { NoResult }` 时调用:此时 history
    /// 里存在孤立的 tool_call 但既不会再产生真实结果(future 已 drop / cancel 竞态丢失),
    /// 也没有 RepairRecord 授权。补一条"已取消"是唯一安全且语义正确的修复,使 BYOP 请求
    /// 能继续发送,而不是把整段对话永久阻断。
    fn synthesize_byop_missing_cancellation_results(
        &self,
        conversation_id: AIConversationId,
        tool_calls: &[crate::ai::byop_readiness::ToolCallRef],
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<usize> {
        let request_id = format!("byop-preflight:{}", uuid::Uuid::new_v4());
        let mut grouped_messages: HashMap<TaskId, Vec<warp_multi_agent_api::Message>> =
            HashMap::new();
        for tool_call in tool_calls {
            let task_id = &tool_call.key.task_id;
            let tool_call_id = &tool_call.key.tool_call_id;
            // 防御:若该 (task_id, tool_call_id) 已有持久化结果则跳过,避免补出重复 result。
            if self.has_persisted_tool_result(conversation_id, task_id, tool_call_id, ctx) {
                continue;
            }
            grouped_messages
                .entry(TaskId::new(task_id.clone()))
                .or_default()
                .push(Self::byop_synthetic_cancellation_message(
                    &request_id,
                    task_id,
                    tool_call_id,
                ));
        }

        let mut appended = 0;
        for (task_id, messages) in grouped_messages {
            appended +=
                BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
                    history_model.append_byop_preflight_messages_to_task(
                        conversation_id,
                        task_id,
                        messages,
                        ctx,
                    )
                })?;
        }
        Ok(appended)
    }

    /// 构造一条不依赖 `AIAgentActionResult` 的 cancellation `ToolCallResult` message。
    /// 被打断的 tool call 已无对应 action,因此无法走 `byop_action_result_message`;
    /// 这里直接以 `server_message_data` 携带取消状态(与无结构化结果时的格式一致)。
    fn byop_synthetic_cancellation_message(
        request_id: &str,
        task_id: &str,
        tool_call_id: &str,
    ) -> warp_multi_agent_api::Message {
        let server_message_data = serde_json::json!({
            "status": "cancelled",
            "reason": "interrupted_by_user",
        })
        .to_string();
        warp_multi_agent_api::Message {
            fetched_memories: vec![],
            id: uuid::Uuid::new_v4().to_string(),
            task_id: task_id.to_owned(),
            server_message_data,
            citations: vec![],
            message: Some(message::Message::ToolCallResult(message::ToolCallResult {
                tool_call_id: tool_call_id.to_owned(),
                context: None,
                result: None,
            })),
            request_id: request_id.to_owned(),
            timestamp: None,
        }
    }

    fn has_persisted_tool_result(
        &self,
        conversation_id: AIConversationId,
        task_id: &str,
        tool_call_id: &str,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        // 持久化 protobuf `ToolCallResult` 协议只携带 `tool_call_id`,没有 assistant_message_id 反向引用,
        // 因此最严格的匹配只能做到 (task_id, tool_call_id) 二元组。外层 `get_task(&task_id)` 已经
        // 把搜索范围隔离到目标 task,这里再额外校验一次 `msg.task_id`,以防未来调用方拿到非隔离视图。
        let task_id_owned = TaskId::new(task_id.to_owned());
        BlocklistAIHistoryModel::as_ref(ctx)
            .conversation(&conversation_id)
            .and_then(|conversation| conversation.get_task(&task_id_owned))
            .is_some_and(|task| {
                task.messages().any(|msg| {
                    msg.task_id == task_id
                        && matches!(
                            msg.message.as_ref(),
                            Some(message::Message::ToolCallResult(result))
                                if result.tool_call_id == tool_call_id
                        )
                })
            })
    }

    /// `declined_by_user`: the user rejected or stopped the action, which a cancelled result
    /// then says in place of the plain cancellation.
    fn byop_action_result_message(
        request_id: &str,
        result: &AIAgentActionResult,
        declined_by_user: bool,
    ) -> warp_multi_agent_api::Message {
        let structured_result =
            crate::ai::agent_providers::tools::action_result_to_msg_result(result);
        let server_message_data = if let Some(structured_result) = &structured_result {
            crate::ai::agent_providers::tools::text_to_store(structured_result)
        } else if super::command_blacklist::is_blocked_input_result(&result.result) {
            super::command_blacklist::BLOCKED_INPUT_TOOL_RESULT.to_owned()
        } else if declined_by_user && result.result.is_cancelled() {
            crate::ai::agent_providers::tools::declined::DECLINED_BY_USER_RESULT.to_owned()
        } else {
            let status = if result.result.is_cancelled() {
                "cancelled"
            } else {
                "completed"
            };
            crate::ai::agent_providers::tools::serialize_action_result(result).unwrap_or_else(
                || {
                    serde_json::json!({
                        "status": status,
                        "result": result.result.to_string(),
                    })
                    .to_string()
                },
            )
        };

        warp_multi_agent_api::Message {
            fetched_memories: vec![],
            id: uuid::Uuid::new_v4().to_string(),
            task_id: result.task_id.to_string(),
            server_message_data,
            citations: vec![],
            message: Some(message::Message::ToolCallResult(message::ToolCallResult {
                tool_call_id: result.id.to_string(),
                context: None,
                result: structured_result,
            })),
            request_id: request_id.to_owned(),
            timestamp: None,
        }
    }

    fn complete_byop_blocked_request(
        &mut self,
        request_input: RequestInput,
        conversation_id: AIConversationId,
        model_id: LLMId,
        is_queued_prompt: bool,
        error_message: String,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<(AIConversationId, ResponseStreamId)> {
        let response_stream_id = ResponseStreamId::new_local();
        let input_contains_user_query = request_input
            .all_inputs()
            .any(|input| input.is_user_query());
        let is_passive_request = request_input
            .all_inputs()
            .any(|input| input.is_passive_request());

        for input in request_input.all_inputs() {
            if let AIAgentInput::UserQuery {
                referenced_attachments,
                ..
            } = input
            {
                self.maybe_populate_plans_for_ai_document_model(
                    referenced_attachments,
                    conversation_id,
                    ctx,
                );
            }
        }

        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
            history_model.update_conversation_for_new_request_input(
                request_input,
                response_stream_id.clone(),
                self.terminal_surface_id,
                ctx,
            )?;
            history_model.update_conversation_status(
                self.terminal_surface_id,
                conversation_id,
                ConversationStatus::InProgress,
                ctx,
            );
            Ok::<(), anyhow::Error>(())
        })?;

        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
            history_model.mark_response_stream_completed_with_error(
                RenderableAIError::Other {
                    error_message,
                    will_attempt_resume: false,
                    waiting_for_network: false,
                },
                /*recovery_pending*/ false,
                &response_stream_id,
                conversation_id,
                self.terminal_surface_id,
                ctx,
            );
        });

        if input_contains_user_query {
            let pending_document_id = self.context_model.as_ref(ctx).pending_document_id();
            self.context_model.update(ctx, |context_model, ctx| {
                context_model.reset_context_to_default(ctx);
            });
            if let Some(doc_id) = pending_document_id {
                AIDocumentModel::handle(ctx).update(ctx, |model, mctx| {
                    model.set_user_edit_status(&doc_id, AIDocumentUserEditStatus::UpToDate, mctx);
                });
            }
        }

        ctx.emit(BlocklistAIControllerEvent::SentRequest {
            contains_user_query: input_contains_user_query,
            is_queued_prompt,
            model_id,
            stream_id: response_stream_id.clone(),
        });
        if !is_passive_request {
            BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
                history_model.mark_active_conversation_id(
                    conversation_id,
                    self.terminal_surface_id,
                    ctx,
                )
            });
        }
        if input_contains_user_query {
            ctx.dispatch_global_action("workspace:save_app", ());
        }

        Ok((conversation_id, response_stream_id))
    }

    /// Attempts to send a request to the AI model API. Adds context to the input if it
    /// contains a user query. Returns `Err` if the AI input was not able to be sent due to an
    /// existing in-flight request. Emits an event containing a receiver for the AI's output.
    /// If conversation_id is Some, we follow up in that conversation.
    /// If it's None or we can't find a conversation with that ID, we start a new one.
    /// Returns the conversation ID of affected conversation and response stream ID.
    ///
    ///  This function does not handle cancelling any in flight requests (and sending them back as
    /// input) for an existing conversation. Consider calling [`Self::send_custom_ai_input_query`] if
    /// you're trying to send a query with a custom [`AIAgentInput`] type where you'd like the "normal"
    /// flow that handles existing conversations properly.
    fn send_request_input(
        &mut self,
        mut request_input: RequestInput,
        query_metadata: Option<RequestMetadata>,
        default_to_follow_up_on_success: bool,
        recovery: RecoveryBudget,
        is_queued_prompt: bool,
        ctx: &mut ModelContext<Self>,
    ) -> anyhow::Result<(AIConversationId, ResponseStreamId)> {
        // A request sent now would be appended to the history the rewind is about to truncate.
        anyhow::ensure!(
            !self.is_rewind_in_progress(request_input.conversation_id),
            "Conversation {:?} is being rewound",
            request_input.conversation_id
        );

        let history_model = BlocklistAIHistoryModel::handle(ctx);
        if let Some(conversation) = history_model
            .as_ref(ctx)
            .conversation(&request_input.conversation_id)
        {
            request_input.route_cli_subagent_turn_to_cli_agent_model(conversation);
        }
        let request_snapshot = self.conversation_snapshot_for_request(&request_input, ctx)?;
        let mut conversation_data = request_snapshot.conversation_data;
        let conversation_id = conversation_data.id;

        // Cancel any pending auto-resume for this conversation, since the user is sending a new
        // request.
        if let Some(handle) = self
            .pending_auto_resume_handles
            .remove(&request_input.conversation_id)
        {
            handle.abort();
        }
        // 新一轮请求开始,先丢掉之前因 readiness Pending 暂存的旧请求;
        // 如果本次 preflight 又遇到 PendingToolResults,下面会重新写回。
        self.pending_byop_requests.remove(&conversation_id);
        let is_compaction_resend = self.byop_compaction_resends.remove(&conversation_id);

        // Passive background requests never auto-resume: a resume would issue a fresh
        // turn on a conversation the user never sees.
        let is_passive_request = request_input
            .all_inputs()
            .any(|input| input.is_passive_request());
        let recovery = if is_passive_request {
            recovery.without_resume()
        } else {
            recovery
        };

        // Make sure there's no existing response stream for the conversation. If
        // there is, something has gone wrong.
        if self
            .in_flight_response_streams
            .has_active_stream_for_conversation(conversation_id, ctx)
        {
            send_telemetry_from_ctx!(
                TelemetryEvent::AIInputNotSent {
                    entrypoint: query_metadata.as_ref().map(|metadata| metadata.entrypoint),
                    inputs: request_input
                        .all_inputs()
                        .cloned()
                        .map(|input| input.into())
                        .collect(),
                    active_server_conversation_id: conversation_data
                        .server_conversation_token
                        .clone(),
                    active_client_conversation_id: Some(conversation_id),
                },
                ctx
            );
            const AI_INPUT_NOT_SENT_ERROR_STR: &str =
                "Not sending AI input because there is an in-flight request";
            safe_assert!(false, "{}", AI_INPUT_NOT_SENT_ERROR_STR);
            return Err(anyhow::anyhow!(AI_INPUT_NOT_SENT_ERROR_STR));
        }

        // Log an error if tool call results do not have corresponding tool calls in task context
        validate_tool_call_results(
            request_input.all_inputs(),
            &conversation_data.tasks,
            &conversation_data.server_conversation_token,
        );

        let mut request_params = self.build_request_params_for_input(
            &request_input,
            conversation_data.clone(),
            query_metadata.clone(),
            request_snapshot.parent_agent_id,
            request_snapshot.agent_name,
            ctx,
        );
        let preflight_result = self.run_byop_request_preflight(
            &mut request_input,
            &mut conversation_data,
            &mut request_params,
            query_metadata.clone(),
            ctx,
        );
        if let Err(error) = preflight_result {
            if let Some(pending) = error.downcast_ref::<PendingByopToolResultsError>() {
                log::debug!(
                    "[byop-readiness] BYOP request not opened; waiting for pending tool \
                     result(s) category={:?} tool_calls={} conversation_id={} \
                     request_attempt_id={}",
                    pending.category(),
                    pending.tool_call_count(),
                    conversation_data.id,
                    request_params
                        .byop_readiness_attempt_id
                        .as_deref()
                        .unwrap_or("unknown")
                );
                // 把用户的输入暂存,等 conversation 内的 live action 完成、触发 FinishedAction
                // 后,在 `flush_pending_byop_request_after_finished_action` 中重发,避免静默丢失。
                self.pending_byop_requests.insert(
                    conversation_id,
                    PendingByopRequest {
                        request_input,
                        query_metadata,
                        default_to_follow_up_on_success,
                        recovery,
                        is_queued_prompt,
                    },
                );
                return Err(error);
            }
            if let Some(blocked) = error.downcast_ref::<BlockedByopReadinessError>() {
                log::error!(
                    "[byop-readiness] rendering blocked request error category={:?} \
                     conversation_id={} request_attempt_id={}",
                    blocked.category(),
                    conversation_data.id,
                    request_params
                        .byop_readiness_attempt_id
                        .as_deref()
                        .unwrap_or("unknown")
                );
                return self.complete_byop_blocked_request(
                    request_input,
                    conversation_data.id,
                    request_params.model.clone(),
                    is_queued_prompt,
                    crate::ai::byop_readiness::blocked_byop_request_message(),
                    ctx,
                );
            }
            // 持久化路径失败(shared session 不可保存、settings 关闭持久化、SQLite sender 不可用
            // 或 channel 满)时,原本会作为通用 anyhow::Error 冒泡到调用方被 log::error! 静默吞掉,
            // 用户看不到任何反馈。这里把它也走 blocked request UI 路径,让用户能看到失败原因。
            if let Some(persistence_err) =
                error.downcast_ref::<crate::ai::agent::conversation::UpdateConversationError>()
                && matches!(
                    persistence_err,
                    crate::ai::agent::conversation::UpdateConversationError::ByopPreflightPersistenceUnavailable(_)
                    | crate::ai::agent::conversation::UpdateConversationError::ByopPreflightPersistenceSend(_)
                ) {
                    log::error!(
                        "[byop-readiness] rendering blocked request due to persistence failure: \
                         {persistence_err:?} conversation_id={} request_attempt_id={}",
                        conversation_data.id,
                        request_params
                            .byop_readiness_attempt_id
                            .as_deref()
                            .unwrap_or("unknown")
                    );
                    return self.complete_byop_blocked_request(
                        request_input,
                        conversation_data.id,
                        request_params.model.clone(),
                        is_queued_prompt,
                        "ZapNG couldn't save the BYOP conversation state needed to send this \
                         request. Check that conversation persistence is enabled and that there \
                         is enough disk space, then try again."
                            .to_owned(),
                        ctx,
                    );
                }
            return Err(error);
        }

        // A request that would overflow the model's window waits for a summary of the history
        // first, and is sent once that summary stream ends.
        if !is_compaction_resend && self.should_compact_before_sending(&mut request_params, ctx) {
            match self.send_byop_compaction(conversation_id, ctx) {
                Ok((summary_conversation_id, summary_stream_id)) => {
                    self.byop_requests_awaiting_compaction.insert(
                        conversation_id,
                        (
                            summary_stream_id.clone(),
                            PendingByopRequest {
                                request_input,
                                query_metadata,
                                default_to_follow_up_on_success,
                                recovery,
                                is_queued_prompt,
                            },
                        ),
                    );
                    return Ok((summary_conversation_id, summary_stream_id));
                }
                Err(e) => {
                    log::warn!(
                        "[byop-compaction] could not summarize before sending, sending as is: {e:?}"
                    );
                }
            }
        }

        let server_conversation_token_for_identifiers =
            conversation_data.server_conversation_token.clone();

        let response_stream = ctx.add_model(|ctx| {
            // Create AIIdentifiers for the response stream
            let ai_identifiers = AIIdentifiers {
                server_output_id: None, // Will be populated by the successful response
                server_conversation_id: server_conversation_token_for_identifiers.map(Into::into),
                client_conversation_id: Some(conversation_data.id),
                client_exchange_id: None,
                model_id: Some(request_params.model.clone()),
            };
            ResponseStream::new(request_params.clone(), ai_identifiers, recovery, ctx)
        });
        let response_stream_id = response_stream.as_ref(ctx).id().clone();
        let response_stream_clone = response_stream.clone();
        let input_contains_user_query = request_input
            .all_inputs()
            .any(|input| input.is_user_query());
        ctx.subscribe_to_model(&response_stream, move |me, _, event, ctx| {
            me.handle_response_stream_event(
                input_contains_user_query,
                event,
                &response_stream_clone,
                ctx,
            );
        });

        for input in request_input.all_inputs() {
            if let AIAgentInput::UserQuery {
                referenced_attachments,
                ..
            } = input
            {
                self.maybe_populate_plans_for_ai_document_model(
                    referenced_attachments,
                    conversation_data.id,
                    ctx,
                );
            }
        }

        history_model.update(ctx, |history_model, ctx| {
            match history_model.update_conversation_for_new_request_input(
                request_input,
                response_stream_id.clone(),
                self.terminal_surface_id,
                ctx,
            ) {
                Ok(_) => {
                    history_model.update_conversation_status(
                        self.terminal_surface_id,
                        conversation_data.id,
                        ConversationStatus::InProgress,
                        ctx,
                    );
                }
                Err(e) => {
                    log::warn!("Failed to push new exchange to AI conversation: {e:?}");
                }
            }
        });

        self.in_flight_response_streams.register_new_stream(
            response_stream_id.clone(),
            conversation_data.id,
            response_stream,
            CancellationReason::FollowUpSubmitted {
                is_for_same_conversation: true,
            },
            ctx,
        );

        // Skip the context reset for a fired queued-prompt row (`is_queued_prompt`): its
        // attachments came from the row, not the live staging, so the live `pending_attachments`
        // belong to the user's next prompt and must be preserved.
        if input_contains_user_query && !is_queued_prompt {
            // Get the pending document ID before clearing context
            let pending_document_id = self.context_model.as_ref(ctx).pending_document_id();

            // Reset the context state to the default.
            self.context_model.update(ctx, |context_model, ctx| {
                context_model.reset_context_to_default(ctx);
            });

            // Update the document status to UpToDate after query submission
            if let Some(doc_id) = pending_document_id {
                AIDocumentModel::handle(ctx).update(ctx, |model, mctx| {
                    model.set_user_edit_status(&doc_id, AIDocumentUserEditStatus::UpToDate, mctx);
                });
            }
        }

        if self.native_prompt_conversation_id == Some(conversation_id) && !is_passive_request {
            QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
                queue.finish_native_setup(conversation_id, ctx);
            });
        }
        ctx.emit(BlocklistAIControllerEvent::SentRequest {
            contains_user_query: input_contains_user_query,
            is_queued_prompt,
            model_id: request_params.model.clone(),
            stream_id: response_stream_id.clone(),
        });
        if !is_passive_request {
            history_model.update(ctx, |history_model, ctx| {
                history_model.mark_active_conversation_id(
                    conversation_data.id,
                    self.terminal_surface_id,
                    ctx,
                );
            });
        }

        // Trigger a snapshot save to persist the agent view state when a user query is sent.
        // This ensures the agent view is restored if the app restarts.
        if input_contains_user_query {
            ctx.dispatch_global_action("workspace:save_app", ());
        }

        Ok((conversation_data.id, response_stream_id))
    }

    /// Marks `conversation_id` as being rewound, or as done with it. While it is marked, no
    /// request is sent for the conversation.
    pub fn set_rewind_in_progress(&mut self, conversation_id: AIConversationId, in_progress: bool) {
        if in_progress {
            self.rewinds_in_progress.insert(conversation_id);
        } else {
            self.rewinds_in_progress.remove(&conversation_id);
        }
    }

    /// Whether `conversation_id` is being rewound.
    pub fn is_rewind_in_progress(&self, conversation_id: AIConversationId) -> bool {
        self.rewinds_in_progress.contains(&conversation_id)
    }

    /// Whether any conversation of this controller is being rewound.
    pub fn is_any_rewind_in_progress(&self) -> bool {
        !self.rewinds_in_progress.is_empty()
    }

    /// Cancels a pending AI request response stream, given the exchange ID, if it exists.
    /// Returns true if a pending stream was found and canceled, false otherwise.
    pub fn try_cancel_pending_response_stream(
        &mut self,
        stream_id: &ResponseStreamId,
        reason: CancellationReason,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        self.in_flight_response_streams
            .try_cancel_stream(stream_id, reason, ctx)
    }

    /// Returns whether `conversation_id` has an in-flight response stream.
    pub fn has_active_stream_for_conversation(
        &self,
        conversation_id: AIConversationId,
        ctx: &AppContext,
    ) -> bool {
        self.in_flight_response_streams
            .has_active_stream_for_conversation(conversation_id, ctx)
    }

    /// True when nothing prevents dispatching a fresh, automatic request for `conversation_id`
    /// right now: native setup (if any) has finished, and no response stream is currently
    /// active.
    pub(crate) fn can_dispatch_queued_warp_agent_prompt(
        &self,
        conversation_id: AIConversationId,
        ctx: &AppContext,
    ) -> bool {
        !QueuedQueryModel::as_ref(ctx).is_dispatch_blocked(conversation_id)
            && !self.has_active_stream_for_conversation(conversation_id, ctx)
            && BlocklistAIHistoryModel::as_ref(ctx)
                .conversation(&conversation_id)
                .is_some_and(|conversation| {
                    !conversation.has_active_subagent()
                        && (conversation.exchange_count() == 0
                            || matches!(
                                conversation.status(),
                                ConversationStatus::Success
                            )
                            // The status is held in progress so the conversation never looks
                            // finished between a stop hook and the follow-up it asked for.
                            || hooks::turn::is_awaiting_follow_up(conversation_id, ctx))
                })
    }

    #[cfg(test)]
    pub fn register_mock_stream_for_test(
        &mut self,
        stream_id: ResponseStreamId,
        conversation_id: AIConversationId,
        stream: ModelHandle<ResponseStream>,
        ctx: &mut ModelContext<Self>,
    ) {
        let stream_clone = stream.clone();
        ctx.subscribe_to_model(&stream, move |me, _, event, ctx| {
            me.handle_response_stream_event(false, event, &stream_clone, ctx);
        });
        self.in_flight_response_streams.register_new_stream(
            stream_id,
            conversation_id,
            stream,
            CancellationReason::ManuallyCancelled,
            ctx,
        );
    }

    /// Cancels 'progress' for the active conversation if there is one:
    ///  * If there is an in-flight request, cancels it.
    ///  * Else, if the request finished, but actions from the response are pending or mid-execution, cancels all of them.
    pub fn cancel_conversation_progress(
        &mut self,
        conversation_id: AIConversationId,
        reason: CancellationReason,
        ctx: &mut ModelContext<Self>,
    ) {
        self.cancel_conversation_progress_routed(conversation_id, reason, ctx);
    }

    /// [`Self::cancel_conversation_progress`], reporting who ended up cancelling the turn. A
    /// conversation driven by an external harness has its turn interrupted by that harness,
    /// which settles the conversation status itself. The bookkeeping that is independent of who
    /// runs the turn happens either way.
    pub(crate) fn cancel_conversation_progress_routed(
        &mut self,
        conversation_id: AIConversationId,
        reason: CancellationReason,
        ctx: &mut ModelContext<Self>,
    ) -> CancellationRoute {
        // Restore the user's keyboard focus if a background computer-use session is still active
        // for this conversation. ctrl-c / stop / pane-close all funnel through here, and on
        // cancellation the computer-use subagent never produces a normal SubagentResult, so the
        // normal-completion teardown in `Conversation` is skipped. Scoped to this conversation so a
        // concurrent background session in another conversation is left intact; idempotent and a
        // no-op when this conversation has no active background session.

        // Cancel any pending auto-resume for this conversation.
        if let Some(handle) = self.pending_auto_resume_handles.remove(&conversation_id) {
            handle.abort();
        }

        // Discard any queued passive suggestion results for this conversation.
        self.pending_passive_suggestion_results
            .remove(&conversation_id);

        // Remove any locked pending-LRC queries so they don't linger after cancellation.
        QueuedQueryModel::handle(ctx).update(ctx, |model, ctx| {
            model.remove_pending_lrc_rows(conversation_id, ctx);
        });

        // A prompt still waiting on its hooks is given up on. A turn whose success is waiting on
        // its stop hooks keeps waiting when the status stays in progress; otherwise this
        // cancellation settles the status below and the hooks' answer no longer matters.
        hooks::prompt::cancel_pending(conversation_id, ctx);
        let outcome = reason.conversation_outcome();
        let dropped_held_turn = !matches!(outcome, CancellationOutcome::KeepInProgress)
            && hooks::turn::cancel_held_turn(conversation_id, ctx);
        // A prompt held until the turn's tool calls finish is not sent once the turn is stopped.
        if !matches!(outcome, CancellationOutcome::KeepInProgress) {
            self.pending_byop_requests.remove(&conversation_id);
        }

        if self.cancel_via_external_harness(conversation_id, ctx) {
            return CancellationRoute::ExternalHarness;
        }

        if !self
            .in_flight_response_streams
            .try_cancel_streams_for_conversation(conversation_id, reason, ctx)
        {
            // No active stream whose cancellation would mark the conversation `Cancelled`.
            // A parked auto-resume was aborted above; nothing else will move the
            // conversation out of TransientError, so surface the cancellation directly.
            // Likewise for a turn whose success was being held for its stop hooks.
            //
            // TODO(REMOTE-1950): Track the parked auto-resume as a first-class cancelable so its
            // cancellation flows through the same `AfterStreamFinished` path, dropping this special case.
            let history_model = BlocklistAIHistoryModel::handle(ctx);
            let settled_status = match outcome {
                CancellationOutcome::Cancelled => {
                    let is_recovering = history_model
                        .as_ref(ctx)
                        .conversation(&conversation_id)
                        .is_some_and(|conversation| conversation.status().is_transient_error());
                    (is_recovering || dropped_held_turn).then_some(ConversationStatus::Cancelled)
                }
                CancellationOutcome::Succeeded => {
                    dropped_held_turn.then_some(ConversationStatus::Success)
                }
                CancellationOutcome::KeepInProgress | CancellationOutcome::FinalizedExternally => {
                    None
                }
            };
            if let Some(status) = settled_status {
                history_model.update(ctx, |history_model, ctx| {
                    history_model.update_conversation_status(
                        self.terminal_surface_id,
                        conversation_id,
                        status,
                        ctx,
                    );
                });
            }

            // Otherwise, cancel pending actions and update the input state.
            self.action_model.update(ctx, |action_model, ctx| {
                action_model.cancel_all_pending_actions(conversation_id, Some(reason), ctx);
            });
            self.set_input_mode_for_cancellation(ctx);
        }
        CancellationRoute::Local
    }

    /// Finalizes a conversation as a terminal failure because an agent-issued
    /// command caused the shell process to exit (e.g. it ran `exit`, or ran a
    /// failing command after enabling `set -e`).
    ///
    /// Invoked from the terminal view's shell-exit handler before the pane is
    /// torn down. The conversation is moved into a terminal `Error` state with a
    /// shell-exit message (naming the secret-redacted `command` that exited the
    /// shell) so that the Oz run reports `FAILED` (with an explanation) instead
    /// of "Cancelled by user", and so the subsequent pane-close cancellation —
    /// which is guarded by `is_in_progress` — becomes a no-op and cannot
    /// overwrite the failure.
    pub fn fail_conversation_due_to_shell_exit(
        &mut self,
        conversation_id: AIConversationId,
        command: String,
        ctx: &mut ModelContext<Self>,
    ) {
        self.fail_conversation(
            conversation_id,
            RenderableAIError::AgentExitedShell { command },
            CancellationReason::AgentExitedShell,
            ctx,
        );
    }

    /// Finalizes `conversation_id` as a terminal `Error` with `message` because an agent hook
    /// ended the run.
    pub fn fail_conversation_due_to_hook(
        &mut self,
        conversation_id: AIConversationId,
        message: String,
        ctx: &mut ModelContext<Self>,
    ) {
        self.fail_conversation(
            conversation_id,
            RenderableAIError::other(message),
            CancellationReason::HookEndedRun,
            ctx,
        );
    }

    /// Moves a running conversation to a terminal `Error`. `reason` must be one whose
    /// cancellation outcome is `FinalizedExternally`, so cancelling the in-flight work does not
    /// overwrite the failure.
    fn fail_conversation(
        &mut self,
        conversation_id: AIConversationId,
        failure: RenderableAIError,
        reason: CancellationReason,
        ctx: &mut ModelContext<Self>,
    ) {
        debug_assert!(matches!(
            reason.conversation_outcome(),
            CancellationOutcome::FinalizedExternally
        ));
        let terminal_surface_id = self.terminal_surface_id;
        let history_model = BlocklistAIHistoryModel::handle(ctx);

        // Only act on conversations that are still running. A finished
        // conversation (e.g. the agent already completed) must not be
        // retroactively marked as failed.
        let is_in_progress = history_model
            .as_ref(ctx)
            .conversation(&conversation_id)
            .is_some_and(|conversation| conversation.status().is_in_progress());
        if !is_in_progress {
            return;
        }

        // Finish any in-flight response stream(s) with the failure. This marks the streaming
        // exchange(s) as errored, sets the conversation to `Error` (with a message), and renders
        // the failure inline. We then cancel the underlying request so it stops streaming; the
        // cancellation does not overwrite the status because `mark_request_cancelled` ignores a
        // reason that is finalized externally.
        let stream_ids = self
            .in_flight_response_streams
            .stream_ids_for_conversation(conversation_id, ctx);
        let had_in_flight_stream = !stream_ids.is_empty();
        for stream_id in &stream_ids {
            let error = failure.clone();
            history_model.update(ctx, |history_model, ctx| {
                history_model.mark_response_stream_completed_with_error(
                    error,
                    /* recovery_pending */ false,
                    stream_id,
                    conversation_id,
                    terminal_surface_id,
                    ctx,
                );
            });
            self.try_cancel_pending_response_stream(stream_id, reason, ctx);
        }

        // Stop any pending or mid-execution actions so a queued action result
        // can't subsequently move the conversation back to Success/Cancelled.
        self.action_model.update(ctx, |action_model, ctx| {
            action_model.cancel_all_pending_actions(conversation_id, Some(reason), ctx);
        });

        // If there was no in-flight stream to attach the error to (e.g. the agent
        // ran `exit` and no follow-up request was in flight), set the terminal
        // `Error` status directly, recording the structured shell-exit error so
        // status consumers (Oz task sync and the ambient SDK driver) classify it
        // as FAILED rather than a generic ERROR.
        if !had_in_flight_stream {
            history_model.update(ctx, |history_model, ctx| {
                history_model.update_conversation_status_with_error(
                    terminal_surface_id,
                    conversation_id,
                    ConversationStatus::Error,
                    Some(failure),
                    ctx,
                );
            });
        }
    }

    /// Clears finished action results for a conversation. Used when reverting.
    pub fn clear_finished_action_results(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.action_model.update(ctx, |action_model, _| {
            action_model.clear_finished_action_results(conversation_id);
        });
    }

    /// Cancels the in-flight request for the given conversation, if there is one.
    ///
    /// Returns `true` if a request was actually cancelled.
    pub fn cancel_request(
        &mut self,
        response_stream_id: &ResponseStreamId,
        reason: CancellationReason,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        self.in_flight_response_streams
            .try_cancel_stream(response_stream_id, reason, ctx)
    }

    fn start_title_generation(
        &mut self,
        pending_title_generation: PendingTitleGeneration,
        stream_id: ResponseStreamId,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        let terminal_surface_id = self.terminal_surface_id;
        let _ = ctx.spawn(
            async move {
                let result = crate::ai::agent_providers::chat_stream::generate_title_via_byop(
                    &pending_title_generation.input,
                    &pending_title_generation.user_query,
                    &pending_title_generation.task_id,
                )
                .await;
                (pending_title_generation.task_id, result)
            },
            move |_me, (task_id, result), ctx| match result {
                Ok(Some(title)) => {
                    log::info!("[byop] title generated: {title:?}");
                    let client_actions = vec![ClientAction {
                        action: Some(Action::UpdateTaskDescription(UpdateTaskDescription {
                            task_id,
                            description: title,
                        })),
                    }];
                    BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
                        match history_model.apply_client_actions(
                            &stream_id,
                            client_actions,
                            conversation_id,
                            terminal_surface_id,
                            &SkillPathOrigin::Unavailable,
                            ctx,
                        ) {
                            Ok(()) => {
                                ctx.emit(BlocklistAIHistoryEvent::UpdatedConversationMetadata {
                                    terminal_surface_id: Some(terminal_surface_id),
                                    conversation_id,
                                });
                            }
                            Err(e) => {
                                log::warn!("[byop] title update failed: {e:#}");
                            }
                        }
                    });
                }
                Ok(None) => {
                    log::warn!("[byop] title gen returned empty content; skip");
                }
                Err(e) => {
                    log::warn!("[byop] title gen failed: {e:#}; skip");
                }
            },
        );
    }

    /// Applies one MAA response event to `conversation_id`: dispatches on its type.
    /// viewers, then dispatches on its type. `did_input_contain_user_query` is what the sender
    /// knew when the request went out; `None` derives it from the exchanges this stream added,
    /// for drivers whose inputs only exist once their messages have streamed in.
    pub(super) fn apply_response_event(
        &mut self,
        stream_id: &ResponseStreamId,
        conversation_id: AIConversationId,
        event: warp_multi_agent_api::ResponseEvent,
        did_input_contain_user_query: Option<bool>,
        response_stream: Option<&ModelHandle<ResponseStream>>,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(event) = event.r#type else {
            return;
        };
        let history_model = BlocklistAIHistoryModel::handle(ctx);
        match event {
            warp_multi_agent_api::response_event::Type::Init(init_event) => {
                history_model.update(ctx, |history_model, ctx| {
                    history_model.initialize_output_for_response_stream(
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        init_event,
                        ctx,
                    );

                    // Clear the forked_from token after the first Init event.
                    // For forked conversations, we only need to send this once so
                    // viewers can update their conversation's server token. After
                    // that, the viewer's conversation uses the new token directly.
                    if let Some(conversation) = history_model.conversation_mut(&conversation_id) {
                        conversation.clear_forked_from_server_conversation_token();
                    }
                });
            }
            warp_multi_agent_api::response_event::Type::Finished(finished_event) => {
                let did_input_contain_user_query =
                    did_input_contain_user_query.unwrap_or_else(|| {
                        history_model
                            .as_ref(ctx)
                            .conversation(&conversation_id)
                            .is_some_and(|conversation| {
                                conversation
                                    .new_exchange_ids_for_response(stream_id)
                                    .filter_map(|id| conversation.exchange_with_id(id))
                                    .any(AIAgentExchange::has_user_query)
                            })
                    });
                let mut summary = None;
                let mut compaction_limit = None;
                if let Some(response_stream) = response_stream {
                    let completed_successfully = matches!(
                        finished_event.reason.as_ref(),
                        Some(
                            warp_multi_agent_api::response_event::stream_finished::Reason::Done(_)
                        ) | None
                    );
                    if completed_successfully
                        && let Some(pending_title_generation) = response_stream
                            .update(ctx, |response_stream, _| {
                                response_stream.take_pending_title_generation()
                            })
                    {
                        self.start_title_generation(
                            pending_title_generation,
                            stream_id.clone(),
                            conversation_id,
                            ctx,
                        );
                    }
                    // ZapNG BYOP 本地会话压缩:在 stream finished 前拿 summarization 标志
                    let summarize_overflow = response_stream.as_ref(ctx).summarization_overflow();
                    let summary_source = summarize_overflow.map(|_| {
                        crate::ai::agent_providers::chat_stream::summary_source(
                            response_stream.as_ref(ctx).params(),
                        )
                    });
                    compaction_limit = response_stream.as_ref(ctx).params().compaction_limit;
                    summary = summarize_overflow.zip(summary_source);
                }
                self.handle_response_stream_finished(
                    stream_id,
                    finished_event,
                    conversation_id,
                    did_input_contain_user_query,
                    summary,
                    compaction_limit,
                    ctx,
                );
            }
            warp_multi_agent_api::response_event::Type::ClientActions(actions) => {
                let client_actions = actions.actions;
                let hook_observations =
                    hooks::stream::collect_observations(&client_actions, conversation_id, ctx);
                let skill_path_origin =
                    SessionContext::from_session(self.active_session.as_ref(ctx), ctx)
                        .skill_path_origin();
                let apply_result = history_model.update(ctx, |history_model, ctx| {
                    history_model.apply_client_actions(
                        stream_id,
                        client_actions,
                        conversation_id,
                        self.terminal_surface_id,
                        &skill_path_origin,
                        ctx,
                    )
                });
                if let Err(e) = apply_result {
                    report_error!(
                        anyhow::Error::new(e)
                            .context("Failed to apply client actions to conversation")
                    );
                }
                if !hook_observations.is_empty() {
                    let conversation_after = history_model
                        .as_ref(ctx)
                        .conversation_for_response_stream(stream_id);
                    hooks::stream::observe(
                        stream_id,
                        conversation_id,
                        conversation_after,
                        hook_observations,
                        &self.active_session,
                        ctx,
                    );
                }
                self.record_streamed_tool_call_results_as_finished(stream_id, conversation_id, ctx);
            }
        }
    }

    /// For drivers that run their own tools, tool call results arrive as streamed messages
    /// rather than from the action model, which would otherwise still treat the matching tool
    /// calls as pending and try to execute them locally.
    fn record_streamed_tool_call_results_as_finished(
        &mut self,
        stream_id: &ResponseStreamId,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        let history_model = BlocklistAIHistoryModel::as_ref(ctx);
        let Some(conversation) = history_model.conversation(&conversation_id) else {
            return;
        };
        if conversation.driver().executes_tool_calls_locally() {
            return;
        }
        let streamed_results = conversation
            .new_exchange_ids_for_response(stream_id)
            .filter_map(|exchange_id| conversation.exchange_with_id(exchange_id))
            .flat_map(|exchange| {
                exchange
                    .input
                    .iter()
                    .filter_map(|input| input.action_result().cloned())
            })
            .collect_vec();
        for result in streamed_results {
            if self
                .action_model
                .as_ref(ctx)
                .get_action_result(&result.id)
                .is_none()
            {
                self.action_model.update(ctx, |action_model, ctx| {
                    action_model.apply_finished_action_result(conversation_id, result, ctx);
                });
            }
        }
    }

    fn handle_response_stream_event(
        &mut self,
        did_input_contain_user_query: bool,
        event: &ResponseStreamEvent,
        response_stream: &ModelHandle<ResponseStream>,
        ctx: &mut ModelContext<Self>,
    ) {
        let stream_id = response_stream.as_ref(ctx).id().clone();

        match event {
            ResponseStreamEvent::ReceivedEvent(event) => {
                // Dynamic lookup handles conversation splits mid-stream.
                let Some(conversation_id) = BlocklistAIHistoryModel::as_ref(ctx)
                    .conversation_for_response_stream(&stream_id)
                else {
                    log::warn!("Could not find conversation for response stream: {stream_id:?}");
                    return;
                };
                let Some(event) = event.consume() else {
                    debug_assert!(
                        false,
                        "This model should only have a single subscriber that takes ownership over the event."
                    );
                    return;
                };
                let history_model = BlocklistAIHistoryModel::handle(ctx);
                match event {
                    Ok(event) => {
                        self.apply_response_event(
                            &stream_id,
                            conversation_id,
                            event,
                            Some(did_input_contain_user_query),
                            Some(response_stream),
                            ctx,
                        );
                    }
                    Err(e) => {
                        // A provider-confirmed context-window overflow is compacted and retried
                        // once. The stream-end handler starts the summary; the queued resume
                        // follows it. A second overflow for the same request is final.
                        if matches!(
                            e.as_ref(),
                            AIApiError::Other(error)
                                if error
                                    .downcast_ref::<crate::ai::agent_providers::context_overflow::ByopContextOverflowError>()
                                    .is_some()
                        ) && crate::ai::byop_compaction::overflow::should_recover_overflow(
                            &crate::ai::byop_compaction::CompactionConfig::from_settings(ctx),
                            self.byop_overflow_retries.contains(&stream_id),
                        ) {
                            self.byop_overflow_retries.insert(stream_id.clone());
                            log::info!(
                                "[byop-compaction] provider confirmed a context-window overflow: \
                                 compacting and retrying once"
                            );
                            self.byop_auto_compaction_due.insert(stream_id.clone());
                        }
                        if matches!(e.as_ref(), AIApiError::QuotaLimit) {
                            // ZapNG(Phase 3c A1):删除
                            // `AIRequestUsageModel::enable_buy_credits_banner` 调用。
                            // 本地化后 BYOP 场景下不存在"购买额外 credits"业务。
                        }

                        // A resume scheduled for this failure keeps the conversation in
                        // the non-terminal TransientError status instead of Error.
                        let recovery_pending = response_stream
                            .as_ref(ctx)
                            .should_resume_conversation_after_stream_finished();
                        let mut renderable_error: RenderableAIError = (&e).into();
                        if let RenderableAIError::Other {
                            will_attempt_resume,
                            waiting_for_network,
                            ..
                        }
                        | RenderableAIError::TransientNetworkError {
                            will_attempt_resume,
                            waiting_for_network,
                            ..
                        } = &mut renderable_error
                        {
                            // Rendering-only hints; state machine consumers key off the
                            // TransientError conversation status instead.
                            *will_attempt_resume |= recovery_pending;
                            if recovery_pending {
                                let network_status = NetworkStatus::as_ref(ctx);
                                *waiting_for_network = !network_status.is_online();
                            }
                        }

                        history_model.update(ctx, |history_model, ctx| {
                            history_model.mark_response_stream_completed_with_error(
                                renderable_error,
                                recovery_pending,
                                &stream_id,
                                conversation_id,
                                self.terminal_surface_id,
                                ctx,
                            );
                        });
                    }
                }
            }
            ResponseStreamEvent::WaitingForNetwork { waiting } => {
                let Some(conversation_id) = BlocklistAIHistoryModel::as_ref(ctx)
                    .conversation_for_response_stream(&stream_id)
                else {
                    log::warn!("Could not find conversation for response stream: {stream_id:?}");
                    return;
                };
                // Mirror the parked-retry state on the conversation: TransientError while
                // waiting for connectivity, back to InProgress when the retry fires.
                // This event is only emitted after a recoverable request failure parks a
                // retry while offline (see `defer_retry_until_online`), so treating
                // `waiting` as a transient-error state is always correct here.
                let status = if *waiting {
                    ConversationStatus::TransientError
                } else {
                    ConversationStatus::InProgress
                };
                BlocklistAIHistoryModel::handle(ctx).update(ctx, |history_model, ctx| {
                    history_model.update_conversation_status(
                        self.terminal_surface_id,
                        conversation_id,
                        status,
                        ctx,
                    );
                });
            }
            ResponseStreamEvent::AfterStreamFinished { cancellation } => {
                // Before any early return, so a stream whose conversation is gone still drops
                // its observer state.
                hooks::stream::flush_on_stream_end(
                    &stream_id,
                    cancellation.is_some(),
                    &self.active_session,
                    ctx,
                );

                // Cancellations provide conversation_id (survives truncation); otherwise use dynamic lookup.
                let conversation_id = match &cancellation {
                    Some(stream_cancellation) => stream_cancellation.conversation_id,
                    None => {
                        let Some(id) = BlocklistAIHistoryModel::as_ref(ctx)
                            .conversation_for_response_stream(&stream_id)
                        else {
                            log::warn!(
                                "Could not find conversation for response stream: {stream_id:?}"
                            );
                            return;
                        };
                        id
                    }
                };

                let history_model = BlocklistAIHistoryModel::handle(ctx);
                let Some(conversation) = history_model.as_ref(ctx).conversation(&conversation_id)
                else {
                    log::warn!("Conversation not found.");
                    return;
                };
                let new_exchange_ids = conversation.new_exchange_ids_for_response(&stream_id);
                let mut was_passive_request = false;
                let mut is_any_exchange_unfinished = false;
                let mut actions_to_queue = vec![];
                // ZapNG BYOP:收集本轮新加 message id,稍后用于在 EMPTY 分支检测
                // synthetic invalid_arguments 错误标记。**只看本轮 added** 才能避免
                // 在历史里反复命中导致 auto-resume 死循环(标记一旦持久化就永远在)。
                let mut newly_added_message_ids: std::collections::HashSet<MessageId> =
                    std::collections::HashSet::new();

                for new_exchange_id in new_exchange_ids {
                    let Some(exchange) = conversation.exchange_with_id(new_exchange_id) else {
                        log::warn!("Exchange not found.");
                        return;
                    };
                    was_passive_request |= exchange.has_passive_request();
                    is_any_exchange_unfinished |= !exchange.output_status.is_finished();
                    newly_added_message_ids.extend(exchange.added_message_ids.iter().cloned());

                    if let AIAgentOutputStatus::Finished {
                        finished_output: FinishedAIAgentOutput::Success { output },
                        ..
                    } = &exchange.output_status
                    {
                        actions_to_queue.extend(output.get().actions().cloned());
                    }
                }
                // Computed before anything below that needs `ctx` mutably: the conversation
                // reference into the history model must be released first.
                let needs_byop_local_resume = conversation.all_tasks().any(|task| {
                    task.messages().any(|msg| {
                        newly_added_message_ids.contains(&MessageId::new(msg.id.clone()))
                            && matches!(
                                msg.message,
                                Some(message::Message::ToolCallResult(message::ToolCallResult {
                                    result: None,
                                    ..
                                })),
                            )
                            && (msg
                                .server_message_data
                                .contains(r#""error":"invalid_arguments""#)
                                || msg
                                    .server_message_data
                                    .contains(r#""error":"truncated_output""#)
                                || msg
                                    .server_message_data
                                    .contains(r#""_byop_intercepted":true"#))
                    })
                });
                let queued_actions = !actions_to_queue.is_empty();
                if let Some(stream_cancellation) = &cancellation {
                    history_model.update(ctx, |history_model, ctx| {
                        history_model.mark_response_stream_cancelled(
                            &stream_id,
                            conversation_id,
                            self.terminal_surface_id,
                            stream_cancellation.reason,
                            ctx,
                        );
                    });

                    if !was_passive_request
                        && matches!(
                            stream_cancellation.reason.conversation_outcome(),
                            CancellationOutcome::Cancelled
                        )
                    {
                        self.set_input_mode_for_cancellation(ctx);
                    }
                } else if is_any_exchange_unfinished {
                    // Defensive: truncated streams are detected inside `ResponseStream`,
                    // so an unfinished exchange here means an unexpected completion path.
                    log::warn!(
                        "Response stream completed with an unfinished exchange and no error event."
                    );

                    history_model.update(ctx, |history_model, ctx| {
                        history_model.mark_response_stream_completed_with_error(
                            RenderableAIError::transient_network_error(
                                false,
                                false,
                                TransientNetworkErrorKind::UnfinishedExchange,
                            ),
                            /*recovery_pending*/ false,
                            &stream_id,
                            conversation_id,
                            self.terminal_surface_id,
                            ctx,
                        );
                    });
                } else if !actions_to_queue.is_empty() {
                    log::info!(
                        "[byop-diag] queue_actions: count={} ids=[{}] conversation_id={:?}",
                        actions_to_queue.len(),
                        actions_to_queue
                            .iter()
                            .map(|a| format!("{}", a.id))
                            .collect::<Vec<_>>()
                            .join(", "),
                        conversation_id,
                    );
                    self.action_model.update(ctx, |action_model, ctx| {
                        action_model.queue_actions(actions_to_queue, conversation_id, ctx);
                    });
                } else {
                    // ZapNG BYOP:from_args 解析失败时,chat_stream 走 fallback emit
                    // carrier ToolCall(tool=None) + synthetic error ToolCallResult(result=None,
                    // server_message_data 是 invalid_arguments JSON)。两者都走 NoClientRepresentation,
                    // 不入 actions_to_queue,exchange 静默结束 → 模型永远收不到错误反馈,
                    // 用户必须手动再发消息才能让模型重试。
                    //
                    // 检测最近 ~16 条 messages 是否含 BYOP synthetic 错误标记;有的话复用
                    // line 2695+ 的 auto-resume 路径触发重发,让模型立即基于 error tool_result
                    // 修正参数重试。复用 `fresh().without_resume()` 预算,防 LLM 持续输出坏 args 导致死循环。
                    // 只在本轮新加的 messages 里查找 synthetic 错误标记,避免历史持久化的
                    // 同标记反复命中导致死循环。
                    // ZapNG BYOP:没有进入 AIAgentAction 队列的 synthetic
                    // ToolCallResult 需要 auto-resume,否则 exchange 静默结束,模型卡死等结果。
                    // 1. invalid_arguments — from_args 解析失败兜底(原始);truncated_output —
                    //    生成被截断导致参数不完整,同样要让模型重发。
                    // 2. _byop_intercepted — todowrite / webfetch / websearch 等本地拦截
                    //    工具结果。这类工具不走 protobuf executor,直接合成 result,
                    //    没有 AIAgentAction 入队。
                    if needs_byop_local_resume {
                        log::info!(
                            "[byop] detected synthetic local tool_result (invalid_arguments, \
                             truncated_output or _byop_intercepted) without queued action → schedule auto-resume. \
                             conversation_id={conversation_id:?}"
                        );
                        let network_status = NetworkStatus::handle(ctx);
                        let wait_for_online = network_status.as_ref(ctx).wait_until_online();
                        let handle = ctx.spawn(wait_for_online, move |me, _, ctx| {
                            me.pending_auto_resume_handles.remove(&conversation_id);
                            me.resume_conversation_with_recovery_budget(
                                conversation_id,
                                // ZapNG BYOP: keep the original one-shot behaviour for this
                                // synthetic local resume so bad tool arguments cannot loop.
                                RecoveryBudget::fresh().without_resume(),
                                /*is_auto_resume_after_error*/
                                true,
                                vec![],
                                ctx,
                            );
                        });
                        self.pending_auto_resume_handles
                            .insert(conversation_id, handle);
                    }
                }

                // Cancelled streams will handle pending_response_stream updates synchronously.
                if cancellation.is_none() {
                    self.in_flight_response_streams.cleanup_stream(&stream_id);

                    // Run the stop hooks of a turn this stream ended, which may send a
                    // follow-up now that nothing is in flight for the conversation.
                    self.start_held_turn_stop_hooks(conversation_id, ctx);
                }
                // A turn this stream ended as failed set its status before the stream was
                // cleaned up, so its stop hooks waited for this point.
                self.start_ended_turn_stop_hooks(conversation_id, ctx);

                // Before cleaning up the response stream, check if we should attempt to resume.
                // The resume inherits the failed request's remaining recovery budget, so
                // retries and resumes stay bounded by one shared counter, and it waits out the
                // recovery backoff before sending.
                let pending_resume = response_stream.as_ref(ctx).pending_resume();
                if let Some(resume) = pending_resume {
                    let backoff = resume.backoff();
                    let recovery = resume.recovery();
                    let network_status = NetworkStatus::handle(ctx);
                    let wait_for_online = network_status.as_ref(ctx).wait_until_online();
                    let handle = ctx.spawn(
                        async move {
                            Timer::after(backoff).await;
                            wait_for_online.await;
                        },
                        move |me, _, ctx| {
                            // Clean up the pending handle now that the resume is executing.
                            me.pending_auto_resume_handles.remove(&conversation_id);
                            me.resume_conversation_with_recovery_budget(
                                conversation_id,
                                recovery,
                                /*is_auto_resume_after_error*/
                                true,
                                vec![],
                                ctx,
                            );
                        },
                    );
                    self.pending_auto_resume_handles
                        .insert(conversation_id, handle);
                }

                // Clean up the response stream tracking entry now that the stream is complete.
                history_model.update(ctx, |history_model, _| {
                    if let Some(conversation) = history_model.conversation_mut(&conversation_id) {
                        conversation.cleanup_completed_response_stream(&stream_id);
                    }
                });
                ctx.unsubscribe_from_model(response_stream);

                if self.should_refresh_available_llms_on_stream_finish {
                    self.should_refresh_available_llms_on_stream_finish = false;
                    LLMPreferences::handle(ctx).update(ctx, |llm_preferences, ctx| {
                        llm_preferences.refresh_authed_models(ctx);
                    });
                }
                ctx.emit(BlocklistAIControllerEvent::FinishedReceivingOutput {
                    stream_id: stream_id.clone(),
                    conversation_id,
                });

                // ZapNG BYOP auto-compaction: summarize a conversation whose turn ended over the
                // threshold once nothing of that turn is left to run, and send a request that
                // waited for a summary stream once that stream has ended.
                if self.byop_auto_compaction_due.remove(&stream_id)
                    && cancellation.is_none()
                    && !queued_actions
                    && !self
                        .pending_auto_resume_handles
                        .contains_key(&conversation_id)
                    && !self
                        .action_model
                        .as_ref(ctx)
                        .has_unfinished_actions_for_conversation(conversation_id)
                {
                    match self.send_byop_compaction(conversation_id, ctx) {
                        Ok((_, summary_stream_id)) => {
                            // A confirmed overflow gets exactly one compact-and-resume after
                            // this summary. An ordinary pressure compaction has no armed retry.
                            if self.byop_overflow_retries.remove(&stream_id) {
                                self.queue_overflow_retry(conversation_id, summary_stream_id, ctx);
                            }
                        }
                        Err(e) => {
                            self.byop_overflow_retries.remove(&stream_id);
                            log::warn!("[byop-compaction] could not start the summary: {e:?}");
                        }
                    }
                }
                self.send_request_awaiting_compaction(
                    conversation_id,
                    &stream_id,
                    cancellation.is_some(),
                    ctx,
                );
                self.resume_pending_harness_start(
                    conversation_id,
                    &stream_id,
                    cancellation.is_some(),
                    ctx,
                );
                // ZapNG(Phase 3c A1):删除
                // `AIRequestUsageModel::refresh_request_usage_async` 与
                // `maybe_refresh_ai_overages` 调用。两者本质都是服务端计量同步 RPC，
                // 本地化后无作用。
            }
        }
    }

    /// Sets the terminal input state after an AI request is cancelled.
    /// From the user perspective, we downgrade the level of autonomy so:
    /// * Executing a task automatically -> interactive AI input
    /// * Interactive AI input -> interactive shell input
    fn set_input_mode_for_cancellation(&mut self, ctx: &mut ModelContext<Self>) {
        // If the request was cancelled, default to shell mode with autodetection
        // enabled.
        self.input_model.update(ctx, |input_model, ctx| {
            input_model.set_input_config_for_classic_mode(
                input_model
                    .input_config()
                    .with_shell_type()
                    .unlocked_if_autodetection_enabled(false, ctx),
                ctx,
            );
        });
    }

    // ZapNG(Phase 3c A1):删除 `maybe_refresh_ai_overages` 函数。
    // 原实现是“本地 limit 耗尽时从服务端拉取最新 overage 状态”的调优路径，
    // BYOP 本地化后既无 limit 也无 overage，函数本体与唯一调用点都需要一起删除。

    #[expect(
        clippy::too_many_arguments,
        reason = "Keep the existing call signature."
    )]
    pub(super) fn handle_response_stream_finished(
        &mut self,
        stream_id: &ResponseStreamId,
        mut finished_event: warp_multi_agent_api::response_event::StreamFinished,
        conversation_id: AIConversationId,
        did_request_contain_user_query: bool,
        summary: Option<(bool, crate::ai::byop_compaction::commit::SummarySource)>,
        compaction_limit: Option<crate::ai::byop_compaction::overflow::ModelLimit>,
        ctx: &mut ModelContext<Self>,
    ) {
        // ZapNG BYOP 本地会话压缩:在 token_usage move 进下面 closure 前先聚合,
        // 用于 auto overflow 检查(后面 Done 分支用)。The input count already includes the
        // cached tokens, so they are not added again.
        let aggregate_token_count: usize = finished_event
            .token_usage
            .iter()
            .map(|u| u.total_input as usize + u.output as usize)
            .max()
            .unwrap_or(0);

        let history_model = BlocklistAIHistoryModel::handle(ctx);
        history_model.update(ctx, |history_model, _| {
            // Update conversation cost and usage information before updating and
            // persisting the conversation.
            #[allow(deprecated)]
            let request_cost = finished_event
                .request_cost
                .map(|cost| RequestCost::new(cost.exact.into()));
            history_model.update_conversation_cost_and_usage_for_request(
                conversation_id,
                request_cost,
                finished_event.token_usage,
                finished_event.conversation_usage_metadata.take(),
                did_request_contain_user_query,
            );
        });

        let history_model = BlocklistAIHistoryModel::handle(ctx);
        match finished_event.reason {
            Some(warp_multi_agent_api::response_event::stream_finished::Reason::Done(_)) | None => {
                // ZapNG BYOP 本地会话压缩 - 写回 summary
                let is_summary_stream = summary.is_some();
                if let Some((overflow, source)) = summary {
                    history_model.update(ctx, |history_model, _ctx| {
                        if let Some(convo) = history_model.conversation_mut(&conversation_id) {
                            crate::ai::byop_compaction::commit::commit_summarization(
                                convo, overflow, &source,
                            );
                        }
                    });
                }
                let turn_ended = history_model.update(ctx, |history_model, ctx| {
                    history_model.mark_response_stream_completed_successfully(
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    )
                });
                if turn_ended {
                    self.hold_or_finalize_turn(conversation_id, ctx);
                }

                // ZapNG BYOP 本地会话压缩 - auto overflow 触发(对齐 opencode `processor.ts:395-403`)
                // 仅在本流不是摘要本身时检查,防止递归。The summary is sent once the stream
                // has ended with no tool call left to run (see `AfterStreamFinished`), since a
                // turn's tool calls are queued only then.
                if !is_summary_stream
                    && let Some(model_limit) = compaction_limit {
                        let cfg = crate::ai::byop_compaction::CompactionConfig::from_settings(ctx);
                        if crate::ai::byop_compaction::overflow::needs_auto_compaction(
                            &cfg,
                            aggregate_token_count,
                            model_limit,
                        ) {
                            log::info!(
                                "[byop-compaction] auto overflow detected: tokens={aggregate_token_count} threshold={} window={}",
                                crate::ai::byop_compaction::overflow::auto_compaction_threshold(
                                    &cfg,
                                    model_limit
                                ),
                                model_limit.context
                            );
                            self.byop_auto_compaction_due.insert(stream_id.clone());
                        }
                    }
            }
            // ZapNG does not advertise support for the ChatGPT subscription error
            // payload yet, so treat it like any other stream-finished error.
            Some(warp_multi_agent_api::response_event::stream_finished::Reason::Other(_))
            | Some(
                warp_multi_agent_api::response_event::stream_finished::Reason::ChatgptSubscriptionError(_),
            ) => {
                let error_message = crate::t!("ai-controller-error-stream-finished-other");
                history_model.update(ctx, |history_model, ctx| {
                    history_model.mark_response_stream_completed_with_error(
                        RenderableAIError::Other {
                            error_message,
                            will_attempt_resume: false,
                            waiting_for_network: false,
                        },
                        /*recovery_pending*/ false,
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    );
                });
            }
            Some(warp_multi_agent_api::response_event::stream_finished::Reason::ContextWindowExceeded(_)) => {
                let error_message = crate::t!("ai-controller-error-context-window-exceeded");
                history_model.update(ctx, |history_model, ctx| {
                    history_model.mark_response_stream_completed_with_error(
                        RenderableAIError::ContextWindowExceeded(error_message),
                        /*recovery_pending*/ false,
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    );
                });
            }
            Some(warp_multi_agent_api::response_event::stream_finished::Reason::QuotaLimit(_)) => {
                history_model.update(ctx, |history_model, ctx| {
                    history_model.mark_response_stream_completed_with_error(
                        RenderableAIError::QuotaLimit,
                        /*recovery_pending*/ false,
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    );
                });
            }
            Some(warp_multi_agent_api::response_event::stream_finished::Reason::LlmUnavailable(_)) => {
                let error_message = crate::t!("ai-controller-error-llm-unavailable");
                history_model.update(ctx, |history_model, ctx| {
                    history_model.mark_response_stream_completed_with_error(
                        RenderableAIError::Other {
                            error_message,
                            will_attempt_resume: false,
                            waiting_for_network: false,
                        },
                        /*recovery_pending*/ false,
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    );
                });
            }
            Some(warp_multi_agent_api::response_event::stream_finished::Reason::InvalidApiKey(details)) => {
                use warp_multi_agent_api::LlmProvider;
                let is_aws_bedrock = details
                    .provider
                    .try_into()
                    .ok()
                    .is_some_and(|p: LlmProvider| p == LlmProvider::AwsBedrock);

                let error = if is_aws_bedrock {
                    RenderableAIError::AwsBedrockCredentialsExpiredOrInvalid {
                        model_name: details.model_name,
                    }
                } else {
                    let provider = details.provider.try_into().ok().and_then(|p| match p {
                        LlmProvider::Google => Some("Google"),
                        LlmProvider::Anthropic => Some("Anthropic"),
                        LlmProvider::Openai => Some("OpenAI"),
                        LlmProvider::Xai => Some("xAI"),
                        LlmProvider::Openrouter => Some("OpenRouter"),
                        LlmProvider::AwsBedrock
                        | LlmProvider::GeminiEnterprise
                        | LlmProvider::Unknown => None,
                    });
                    RenderableAIError::InvalidApiKey {
                        provider: provider.unwrap_or("Unknown").to_string(),
                        model_name: details.model_name,
                    }
                };

                history_model.update(ctx, |history_model, ctx| {
                    history_model.mark_response_stream_completed_with_error(
                        error,
                        /*recovery_pending*/ false,
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    );
                });
            }
            Some(warp_multi_agent_api::response_event::stream_finished::Reason::InternalError(
                warp_multi_agent_api::response_event::stream_finished::InternalError{ message})) => {
                let error_message = crate::t!(
                    "ai-controller-error-stream-internal-error",
                    message = message.clone()
                );
                history_model.update(ctx, |history_model, ctx| {
                    history_model.mark_response_stream_completed_with_error(
                        RenderableAIError::Other {
                            error_message,
                            will_attempt_resume: false,
                            waiting_for_network: false,
                        },
                        /*recovery_pending*/ false,
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    );
                });
            }
            Some(warp_multi_agent_api::response_event::stream_finished::Reason::MaxTokenLimit(_)) => {
                let error_message = crate::t!("ai-controller-error-context-window-exceeded");
                history_model.update(ctx, |history_model, ctx| {
                    history_model.mark_response_stream_completed_with_error(
                        RenderableAIError::ContextWindowExceeded(error_message),
                        /*recovery_pending*/ false,
                        stream_id,
                        conversation_id,
                        self.terminal_surface_id,
                        ctx,
                    );
                });
            }
        }

        if finished_event.should_refresh_model_config {
            LLMPreferences::handle(ctx).update(ctx, |llm_preferences, ctx| {
                llm_preferences.refresh_authed_models(ctx);
            });
        }
    }
}

impl Entity for BlocklistAIController {
    type Event = BlocklistAIControllerEvent;
}

#[derive(Clone)]
pub struct ClientIdentifiers {
    pub conversation_id: AIConversationId,
    pub client_exchange_id: AIAgentExchangeId,
    /// Not populated for restored AI blocks.
    pub response_stream_id: Option<ResponseStreamId>,
}

/// The base model the next Agent Mode request from `terminal_surface_id` uses.
fn active_base_model_id(terminal_surface_id: EntityId, app: &AppContext) -> LLMId {
    LLMPreferences::as_ref(app)
        .get_active_base_model(app, Some(terminal_surface_id))
        .id
        .clone()
}

#[allow(clippy::too_many_arguments)]
fn input_for_query(
    query: String,
    task_id: &TaskId,
    conversation_id: AIConversationId,
    static_query_type: Option<StaticQueryType>,
    user_query_mode: UserQueryMode,
    running_command: Option<RunningCommand>,
    additional_attachments: HashMap<String, AIAgentAttachment>,
    prompt_attachments: Vec<PendingAttachment>,
    context_model: &BlocklistAIContextModel,
    active_session: &ActiveSession,
    app: &AppContext,
) -> AIAgentInput {
    // Split the resolved attachment set into image context (sent inline) and file references.
    let mut image_context = Vec::new();
    let mut file_attachments = Vec::new();
    for attachment in prompt_attachments {
        match attachment {
            PendingAttachment::Image(image) => image_context.push(AIAgentContext::Image(image)),
            PendingAttachment::File(file) => file_attachments.push(file),
        }
    }

    let context = input_context_for_request(
        true,
        context_model,
        active_session,
        Some(conversation_id),
        image_context,
        app,
    );
    let intended_agent = BlocklistAIHistoryModel::as_ref(app)
        .conversation(&conversation_id)
        .and_then(|c| c.get_task(task_id))
        .and_then(|task| {
            if task.is_root_task() {
                Some(warp_multi_agent_api::AgentType::Primary)
            } else if task.is_cli_subagent() {
                Some(warp_multi_agent_api::AgentType::Cli)
            } else {
                None
            }
        });
    let mut referenced_attachments = parse_context_attachments(&query, context_model, app);
    referenced_attachments.extend(additional_attachments);
    add_pending_file_attachments(&mut referenced_attachments, file_attachments);

    AIAgentInput::UserQuery {
        query,
        context,
        static_query_type,
        referenced_attachments,
        user_query_mode,
        running_command,
        intended_agent,
    }
}

pub(super) fn add_pending_file_attachments(
    referenced_attachments: &mut HashMap<String, AIAgentAttachment>,
    file_attachments: Vec<PendingFile>,
) {
    for file in file_attachments {
        let attachment = AIAgentAttachment::FilePathReference {
            file_id: uuid::Uuid::new_v4().to_string(),
            file_name: file.file_name.clone(),
            file_path: file.file_path.to_string_lossy().to_string(),
        };
        let mut key = file.file_name.clone();
        if referenced_attachments.contains_key(&key) {
            let mut suffix = 1;
            loop {
                key = format!("{} ({suffix})", file.file_name);
                if !referenced_attachments.contains_key(&key) {
                    break;
                }
                suffix += 1;
            }
        }
        referenced_attachments.insert(key, attachment);
    }
}

/// Validates that tool call results have corresponding tool calls in the task context, otherwise
/// logs a warning.
fn validate_tool_call_results<'a>(
    inputs: impl Iterator<Item = &'a AIAgentInput>,
    tasks: &[Task],
    server_conversation_token: &Option<ServerConversationToken>,
) {
    // Create a mapping from tool call IDs to their task IDs
    let mut tool_call_to_task_map: HashMap<String, String> = HashMap::new();
    for task in tasks {
        for message in &task.messages {
            if let Some(message::Message::ToolCall(tool_call)) = &message.message {
                tool_call_to_task_map
                    .insert(tool_call.tool_call_id.clone(), message.task_id.clone());
            }
        }
    }

    // Check each input for tool call results and validate they have corresponding tool calls
    for input in inputs {
        if let AIAgentInput::ActionResult { result, .. } = input {
            let action_id_str = result.id.to_string();
            let server_conversation_id = server_conversation_token
                .as_ref()
                .map(|token| token.as_str())
                .unwrap_or("None");

            if !tool_call_to_task_map.contains_key(&action_id_str) {
                log::warn!(
                    "Found tool call result with ID '{action_id_str}' but no corresponding tool \
                    call in task context. Server conversation ID: '{server_conversation_id}'"
                );
            }
        }
    }
}

fn get_running_command(terminal_model: &TerminalModel) -> Option<RunningCommand> {
    let active_block = terminal_model.block_list().active_block();
    // A command that hosts a conversation's external harness is not a user long-running
    // command: a prompt typed while it runs belongs to the conversation, not to that command.
    // Treating it as one would send the next native prompt as a CLI-subagent query against the
    // harness's own process (and hold it there after the conversation switched back).
    if !active_block.is_active_and_long_running()
        || active_block.is_agent_monitoring()
        || active_block.is_agent_view_command()
    {
        return None;
    }
    let is_alt_screen_active = terminal_model.is_alt_screen_active();
    Some(RunningCommand {
        block_id: active_block.id().clone(),
        command: active_block.command_to_string(),
        grid_contents: if is_alt_screen_active {
            formatted_terminal_contents_for_input(
                terminal_model.alt_screen().grid_handler(),
                None,
                CURSOR_MARKER,
            )
        } else {
            formatted_terminal_contents_for_input(
                active_block.output_grid().grid_handler(),
                // TODO(vorporeal): This is probably too large.
                Some(1000),
                CURSOR_MARKER,
            )
        },
        cursor: CURSOR_MARKER.to_owned(),
        requested_command_id: active_block.requested_command_action_id().cloned(),
        is_alt_screen_active,
    })
}

/// ZapNG BYOP 专用:LRC tag-in / agent-monitored 场景下提取 RunningCommand。
///
/// 上游 `get_running_command` 在 `is_agent_monitoring()` 时返回 None — 因为 ZapNG 自家
/// 路径下 LRC 已 spawn cli subagent 后,server 端持久该状态,后续轮 client 不必重发
/// running_command。但 BYOP 直连模型无服务端持久,**每轮都要把当前 PTY grid 内容
/// 重新带给模型**(否则模型只能看到首轮 grid_contents 之后的盲区)。
///
/// 条件放宽为 `is_agent_in_control_or_tagged_in()` — 覆盖:
///   - tag-in:`InteractionMode::User { did_user_tag_in_agent: true }`(spawn 前)
///   - monitored:`InteractionMode::Agent { ... }`(spawn 后)
///
/// 提取逻辑严格对齐上游:alt-screen 时取 `terminal_model.alt_screen().grid_handler()`
/// 而不是 `active_block.output_grid()`(后者在 alt-screen 期间是空的,
/// 不要再用 `output_to_string_force_full_grid_contents()`,那条路在 nvim 等 TUI 下
/// 会得到空字符串导致 `<attached_running_command>` 块为空,模型抱怨"看不到 command_id")。
fn byop_get_running_command_for_lrc(terminal_model: &TerminalModel) -> Option<RunningCommand> {
    let active_block = terminal_model.block_list().active_block();
    if !active_block.is_active_and_long_running() || active_block.is_agent_view_command() {
        return None;
    }
    if !active_block.is_agent_in_control_or_tagged_in() {
        return None;
    }
    let is_alt_screen_active = terminal_model.is_alt_screen_active();
    Some(RunningCommand {
        block_id: active_block.id().clone(),
        command: active_block.command_to_string(),
        grid_contents: if is_alt_screen_active {
            formatted_terminal_contents_for_input(
                terminal_model.alt_screen().grid_handler(),
                None,
                CURSOR_MARKER,
            )
        } else {
            formatted_terminal_contents_for_input(
                active_block.output_grid().grid_handler(),
                Some(1000),
                CURSOR_MARKER,
            )
        },
        cursor: CURSOR_MARKER.to_owned(),
        requested_command_id: active_block.requested_command_action_id().cloned(),
        is_alt_screen_active,
    })
}

#[cfg(test)]
#[path = "controller/harness_switch_tests.rs"]
mod harness_switch_tests;

#[cfg(test)]
#[path = "controller/stop_tests.rs"]
mod stop_tests;

#[cfg(test)]
#[path = "controller/request_input_tests.rs"]
mod request_input_tests;
