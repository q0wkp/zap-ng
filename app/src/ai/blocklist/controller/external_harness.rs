// Plumbing for harnesses that run outside Warp's agent loop but render through a native
// conversation: the harness translates its own protocol into MAA response events, which flow
// through the same controller path as events from the MAA server. The conversation stays owned
// by this client (so task status syncing keeps working); only the turn itself is the harness's.
use ai_types::{AIAgentActionId, AIConversationId, TaskId};
use uuid::Uuid;
use warp_multi_agent_api::response_event::StreamInit;
use warp_multi_agent_api::{Message, ResponseEvent, response_event};
use warp_util::path::EscapeChar;
use warpui::{ModelContext, SingletonEntity};

use super::response_stream::ResponseStreamId;
use super::{BlocklistAIController, RequestInput};
use crate::ai::agent::conversation::{ConversationDriver, ConversationStatus};
use crate::ai::agent::{AIAgentAttachment, CancellationReason};
use crate::ai::blocklist::history_model::{BlocklistAIHistoryModel, UpdateHistoryError};
use crate::ai::blocklist::queued_query::QueuedQueryModel;
use crate::ai::blocklist::{ExternalPermissionRequest, ExternalQuestion};

/// Identifiers for one harness-driven turn.
#[derive(Clone, Debug)]
pub(crate) struct ExternalHarnessTurn {
    pub stream_id: ResponseStreamId,
    pub request_id: String,
    /// The native conversation the turn renders into.
    pub conversation_id: AIConversationId,
    /// The conversation's root task, which the harness's messages belong to unless they create
    /// a new task.
    pub root_task_id: String,
    /// Whether that root task is still optimistic, so the harness must upgrade it with a
    /// `CreateTask` action. A conversation ZapNG's own agent already ran in has a server-created
    /// root task, and creating another one there would replace it.
    pub needs_create_task: bool,
}

/// A prompt relayed to the external harness driving a native conversation.
#[derive(Clone, Debug)]
pub(in crate::ai) struct ExternalHarnessPrompt {
    pub text: String,
    /// Context the prompt's author attached, kept in its shared-session wire shape so the
    /// harness can decide how to present each kind to its agent.
    pub attachments: Vec<AIAgentAttachment>,
}

/// A request to interrupt the turn an external harness is running, relayed to that harness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalHarnessCancel;

impl BlocklistAIController {
    /// Diverts prompts injected into the bound native conversation to an external harness.
    pub(in crate::ai) fn set_external_harness_prompt_sink(
        &mut self,
        sink: async_channel::Sender<ExternalHarnessPrompt>,
    ) {
        self.external_harness_prompt_sink = Some(sink);
    }

    /// Diverts cancellations of the bound native conversation to the external harness driving
    /// it, which interrupts its agent's turn over its own protocol instead of the terminal.
    pub(crate) fn set_external_harness_cancel_sink(
        &mut self,
        sink: async_channel::Sender<ExternalHarnessCancel>,
    ) {
        self.external_harness_cancel_sink = Some(sink);
    }

    /// Puts a permission the harness's agent asks for to the user, about what the conversation
    /// shows as the tool call `tool_call_id` of `task_id`.
    pub(crate) fn ask_external_permission(
        &mut self,
        conversation_id: AIConversationId,
        task_id: String,
        tool_call_id: String,
        request: ExternalPermissionRequest,
        escape_char: EscapeChar,
        ctx: &mut ModelContext<Self>,
    ) -> ExternalQuestion {
        self.action_model.update(ctx, |action_model, ctx| {
            action_model.ask_external_permission(
                conversation_id,
                AIAgentActionId::from(tool_call_id),
                TaskId::new(task_id),
                request,
                escape_char,
                ctx,
            )
        })
    }

    /// Drops both harness sinks. Prompts and cancellations for the bound conversation then take
    /// the native paths again (queueing, or the terminal interrupt), which is what remains once
    /// the harness's turn driver has stopped.
    pub(in crate::ai) fn release_external_harness_sinks(&mut self) {
        self.external_harness_prompt_sink = None;
        self.external_harness_cancel_sink = None;
    }

    /// Whether a running external harness owns `conversation_id`'s turns, so a cancellation
    /// must go to it rather than to the terminal.
    fn is_cancelled_via_external_harness(
        &self,
        conversation_id: AIConversationId,
        ctx: &ModelContext<Self>,
    ) -> bool {
        self.native_prompt_conversation_id == Some(conversation_id)
            && self
                .external_harness_cancel_sink
                .as_ref()
                .is_some_and(|sink| !sink.is_closed())
            && BlocklistAIHistoryModel::as_ref(ctx)
                .conversation(&conversation_id)
                .is_some_and(|conversation| {
                    // Only a turn that is actually open needs its harness's interrupt. A run
                    // that is idle between turns has nothing to cancel, and routing the cancel
                    // to it would interrupt the next prompt submission for no reason.
                    conversation.driver() == ConversationDriver::ExternalHarness
                        && (conversation.status().is_in_progress()
                            || conversation.status().is_blocked())
                })
    }

    /// Hands a cancellation of `conversation_id` to the external harness driving it. Returns
    /// `false` when no running harness owns the conversation (including a harness whose turn
    /// driver has already stopped), in which case the caller cancels it itself.
    pub(crate) fn cancel_via_external_harness(
        &self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        if !self.is_cancelled_via_external_harness(conversation_id, ctx) {
            return false;
        }
        let Some(sink) = &self.external_harness_cancel_sink else {
            return false;
        };
        log::info!(
            "event=cancel_routed_to_external_harness task_id={:?} terminal_id={:?} conversation_id={conversation_id}",
            self.ambient_agent_task_id,
            self.terminal_surface_id,
        );
        if sink.try_send(ExternalHarnessCancel).is_err() {
            log::info!(
                "event=cancel_fell_back_to_native task_id={:?} terminal_id={:?} conversation_id={conversation_id} reason=harness_stopped",
                self.ambient_agent_task_id,
                self.terminal_surface_id,
            );
            return false;
        }
        true
    }

    /// Ends the harness-driven turn open on `stream_id` as a cancellation, the way an
    /// interrupted native request ends: its exchanges finish as cancelled and the conversation
    /// status follows `reason` (a follow-up that cut the turn short keeps it `InProgress`; an
    /// interrupt marks it `Cancelled`). Viewers see the stream finish.
    pub(in crate::ai) fn cancel_external_harness_turn(
        &mut self,
        stream_id: &ResponseStreamId,
        reason: CancellationReason,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(conversation_id) =
            BlocklistAIHistoryModel::as_ref(ctx).conversation_for_response_stream(stream_id)
        else {
            log::warn!("No conversation for external harness response stream {stream_id:?}");
            return;
        };
        let terminal_surface_id = self.terminal_surface_id;
        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            history.mark_response_stream_cancelled(
                stream_id,
                conversation_id,
                terminal_surface_id,
                reason,
                ctx,
            );
        });
    }

    /// Marks `conversation_id` cancelled when an interrupt arrives with no turn to cut short.
    pub(in crate::ai) fn mark_external_harness_conversation_cancelled(
        &self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        let terminal_surface_id = self.terminal_surface_id;
        BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            history.update_conversation_status(
                terminal_surface_id,
                conversation_id,
                ConversationStatus::Cancelled,
                ctx,
            );
        });
    }

    /// Opens a harness-driven turn on `conversation_id`: registers an exchange with no inputs
    /// for a fresh response stream, marks the conversation in progress, and applies the locally
    /// minted `StreamInit`. The harness must add the user query and task messages through
    /// [`Self::apply_external_harness_event`], as the MAA server does.
    pub(crate) fn begin_external_harness_turn(
        &mut self,
        conversation_id: AIConversationId,
        run_id: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) -> Result<ExternalHarnessTurn, UpdateHistoryError> {
        let history = BlocklistAIHistoryModel::handle(ctx);
        let (conversation_token, root_task_id, needs_create_task) = {
            let conversation = history
                .as_ref(ctx)
                .conversation(&conversation_id)
                .ok_or(UpdateHistoryError::ConversationNotFound(conversation_id))?;
            let root_task_id = conversation.get_root_task_id().clone();
            let needs_create_task = conversation
                .get_task(&root_task_id)
                .is_none_or(|task| task.source().is_none());
            (
                conversation
                    .server_conversation_token()
                    .map(|token| token.as_str().to_string())
                    .unwrap_or_else(|| Uuid::new_v4().to_string()),
                root_task_id,
                needs_create_task,
            )
        };
        let request_id = Uuid::new_v4().to_string();
        let init = StreamInit {
            conversation_id: conversation_token,
            request_id: request_id.clone(),
            run_id: run_id.unwrap_or_default(),
        };
        let stream_id = ResponseStreamId::for_shared_session(&init);

        let request_input = RequestInput::for_task(
            vec![],
            root_task_id.clone(),
            &self.active_session,
            self.get_current_response_initiator(),
            conversation_id,
            self.terminal_surface_id,
            ctx,
        );
        let terminal_surface_id = self.terminal_surface_id;
        history.update(ctx, |history, ctx| {
            history
                .set_driver_for_conversation(conversation_id, ConversationDriver::ExternalHarness);
            history.update_conversation_for_new_request_input(
                request_input,
                stream_id.clone(),
                terminal_surface_id,
                ctx,
            )?;
            history.update_conversation_status(
                terminal_surface_id,
                conversation_id,
                ConversationStatus::InProgress,
                ctx,
            );
            history.set_active_conversation_id(conversation_id, terminal_surface_id, ctx);
            Ok::<_, UpdateHistoryError>(())
        })?;

        self.apply_response_event(
            &stream_id,
            conversation_id,
            ResponseEvent {
                r#type: Some(response_event::Type::Init(init)),
            },
            None,
            None,
            ctx,
        );

        // An external run binds the conversation while it starts up, which also begins the
        // native startup barrier: the barrier is released by the first native request, and a
        // harness never sends one. Holding it here would queue the user's next prompt forever,
        // including the prompt that switches the conversation back to ZapNG's own agent, so
        // release it once the harness has opened its own turn.
        QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
            queue.finish_native_setup(conversation_id, ctx);
        });

        Ok(ExternalHarnessTurn {
            stream_id,
            request_id,
            conversation_id,
            root_task_id: root_task_id.to_string(),
            needs_create_task,
        })
    }

    /// Applies a harness-authored response event to the turn open on `stream_id`.
    pub(in crate::ai) fn apply_external_harness_event(
        &mut self,
        stream_id: &ResponseStreamId,
        event: ResponseEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(conversation_id) =
            BlocklistAIHistoryModel::as_ref(ctx).conversation_for_response_stream(stream_id)
        else {
            log::warn!("No conversation for external harness response stream {stream_id:?}");
            return;
        };
        self.apply_response_event(stream_id, conversation_id, event, None, None, ctx);
    }

    /// Replaces a tool call of `conversation_id` whose response stream is finished: Claude Code
    /// reports what an edit really changed only after the edit's result.
    pub(in crate::ai) fn amend_external_harness_tool_call(
        &mut self,
        conversation_id: AIConversationId,
        message: Message,
        ctx: &mut ModelContext<Self>,
    ) {
        let skill_path_origin = self.skill_path_origin(ctx);
        let amended = BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
            let conversation = history
                .conversation_mut(&conversation_id)
                .ok_or(UpdateHistoryError::ConversationNotFound(conversation_id))?;
            let action = conversation.amend_tool_call(message, &skill_path_origin)?;
            conversation.write_updated_conversation_state(ctx);
            Ok::<_, UpdateHistoryError>(action)
        });
        match amended {
            Ok(action) => self.action_model.update(ctx, |action_model, ctx| {
                action_model.announce_amended_edit(action, ctx);
            }),
            Err(error) => log::warn!("Could not amend an external harness's tool call: {error}"),
        }
    }
}

#[cfg(test)]
#[path = "external_harness_tests.rs"]
mod tests;
