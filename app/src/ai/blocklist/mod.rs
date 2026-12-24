//! This module contains model, controller, and view logic for Blocklist AI.
mod action_model;
pub mod agent_view;
pub(crate) mod approval_memory;
pub mod block;
pub mod code_block;
pub(crate) mod command_blacklist;
mod command_forms;
pub(crate) mod command_lists;
mod context_model;
mod controller;
pub(crate) mod conversation_selection;
pub(crate) mod diff_storage;
pub(crate) mod diff_types;
pub(crate) mod hooks;
mod passive_suggestions;
pub(crate) mod queued_query;
pub(super) use controller::RequestInput;
pub mod history_model;
pub mod inline_action;
mod input_mode_policy;
mod input_model;
mod permissions;
mod persistence;
pub mod prompt;
pub mod suggested_agent_mode_workflow_modal;
pub mod suggested_rule_modal;
mod suggestion_chip_view;
pub mod summarization_cancel_dialog;
pub mod usage;

pub(crate) mod telemetry_banner;
pub(super) mod view_util;

pub use action_model::BlocklistAIActionModel;
#[cfg(test)]
pub(crate) use action_model::ExternalAsker;
#[cfg_attr(target_family = "wasm", allow(unused_imports))]
pub(crate) use action_model::{
    BlocklistAIActionEvent, ExternalAnswer, ExternalEffect, ExternalFileChange, ExternalOptionKind,
    ExternalPermissionOption, ExternalPermissionRequest, ExternalPermissionVerdict,
    ExternalQuestion, ExternalSubject, FileReadResult, PromptSuggestionExecutor,
    PromptSuggestionExecutorEvent, ReadFileContextResult, RequestFileEditsFormatKind,
    SSH_SESSION_ESTABLISHED_NOTE, ShellCommandExecutor, ShellCommandExecutorEvent, apply_edits,
    external_permission_verdict, new_external_action_id, read_local_file_context,
};
#[cfg(any(test, feature = "integration_tests"))]
pub(crate) use block::model::testing::FakeAIBlockModel;
pub(crate) use block::{AIBlock, AIBlockEvent, RequestedEditResolution, init, model};
pub use block::{keyboard_navigable_buttons, toggleable_items};
pub use context_model::BlocklistAIContextModel;
pub(crate) use context_model::{
    AttachmentType, BlocklistAIContextEvent, PendingAttachment, PendingFile,
    block_context_from_terminal_model,
};
pub use controller::BlocklistAIController;
#[cfg_attr(target_family = "wasm", allow(unused_imports))]
pub(in crate::ai) use controller::external_harness::ExternalHarnessPrompt;
#[cfg_attr(target_family = "wasm", allow(unused_imports))]
pub(crate) use controller::external_harness::{ExternalHarnessCancel, ExternalHarnessTurn};
pub use controller::input_context::{
    BLOCK_CONTEXT_ATTACHMENT_REGEX, DIFF_HUNK_ATTACHMENT_REGEX, DRIVE_OBJECT_ATTACHMENT_REGEX,
};
pub(crate) use controller::input_context::{
    drive_object_attachment_for_reference, plan_attachment_for_reference,
};
#[cfg(test)]
pub(crate) use controller::response_stream::ResponseStream;
pub(crate) use controller::response_stream::ResponseStreamId;
pub(crate) use controller::{
    BlocklistAIControllerEvent, CancellationRoute, ClientIdentifiers, SessionContext,
    SlashCommandRequest,
};
pub(crate) use conversation_selection::{
    ConversationSelection, ConversationSelectionEvent, ConversationSelectionHandle,
    PendingQueryState,
};
pub(crate) use history_model::{
    AIQueryHistory, AIQueryHistoryOutputStatus, BeginConversationRenameError,
    BlocklistAIHistoryEvent, BlocklistAIHistoryModel, ConversationStatusUpdate, FORK_PREFIX,
    PRE_REWIND_PREFIX,
};
#[allow(unused_imports)]
pub use input_mode_policy::{InputModePolicy, InputModePolicyHandle, PolicyConfigUpdate};
pub(crate) use input_model::BlocklistAIInputEvent;
pub use input_model::{BlocklistAIInputModel, InputConfig};
pub(crate) use passive_suggestions::{
    LegacyPassiveSuggestionsEvent, LegacyPassiveSuggestionsModel, MaaPassiveSuggestionsEvent,
    MaaPassiveSuggestionsModel, PassiveSuggestionsModels,
};
pub use permissions::{BlocklistAIPermissions, CommandExecutionPermissionAllowedReason};
#[cfg_attr(target_family = "wasm", allow(unused))]
pub(crate) use persistence::PersistedAIInputType;
pub(crate) use persistence::{PersistedAIInput, SerializedBlockListItem};
pub(crate) use queued_query::{
    AutofireAction, QueuedPromptDeliveryMode, QueuedQuery, QueuedQueryEvent, QueuedQueryId,
    QueuedQueryModel, QueuedQueryOrigin, is_lrc_auto_queue_active, is_prompt_steering_enabled,
};
pub use suggestion_chip_view::*;
pub use view_util::error_color;
pub(crate) use view_util::{
    ATTACH_AS_AGENT_MODE_CONTEXT_TEXT, CLAUDE_ORANGE, ai_brand_color, ai_indicator_height,
    format_credits, get_ai_block_overflow_menu_element_position_id,
    get_attached_blocks_chip_element_position_id, render_ai_agent_mode_icon,
    render_ai_follow_up_icon,
};

pub use crate::ai::blocklist::block::{TextLocation, secret_redaction};
