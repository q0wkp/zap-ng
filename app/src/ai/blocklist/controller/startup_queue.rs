use warpui::{ModelContext, SingletonEntity};

use super::BlocklistAIController;
use crate::ai::agent::conversation::AIConversationId;
use crate::ai::blocklist::{
    AutofireAction, BlocklistAIHistoryModel, QueuedPromptDeliveryMode, QueuedQueryId,
    QueuedQueryModel,
};

impl BlocklistAIController {
    /// Binds this controller to a native conversation before follow-ups can be queued against
    /// it, switching that conversation's queue to [`QueuedPromptDeliveryMode::Steering`] and
    /// holding dispatch until the initial prompt is sent. Idempotent.
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    pub(crate) fn bind_native_prompt_conversation(
        &mut self,
        restored_conversation_id: Option<AIConversationId>,
        ctx: &mut ModelContext<Self>,
    ) -> AIConversationId {
        if let Some(id) = self.native_prompt_conversation_id {
            return id;
        }
        let id = restored_conversation_id.unwrap_or_else(|| {
            BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
                history.start_new_conversation(self.terminal_surface_id, false, false, ctx)
            })
        });
        self.native_prompt_conversation_id = Some(id);
        QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
            queue.begin_native_setup(id, ctx);
            queue.set_delivery_mode(id, QueuedPromptDeliveryMode::Steering);
        });
        id
    }

    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    pub(crate) fn native_prompt_conversation_id(&self) -> Option<AIConversationId> {
        self.native_prompt_conversation_id
    }

    /// Unbinds this controller from its native conversation, dropping any prompts still queued
    /// for it (e.g. the run ended before setup finished, or before a dispatch that was deferred
    /// behind an active CLI subagent could go out) and releasing the native setup barrier if it
    /// was still held -- otherwise this conversation would stay permanently dispatch-blocked for
    /// any future local queueing against it, since nothing else would ever release that barrier.
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    pub(crate) fn unbind_native_prompt_conversation(&mut self, ctx: &mut ModelContext<Self>) {
        let Some(id) = self.native_prompt_conversation_id.take() else {
            return;
        };
        let unsent_count = QueuedQueryModel::as_ref(ctx).queue(id).len();
        log::info!("event=native_queue_stopped conversation_id={id} unsent_count={unsent_count}",);
        QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
            queue.clear_queue(id, ctx);
            queue.finish_native_setup(id, ctx);
        });
    }

    /// Sends a prepared queued prompt from this surface's queue as its own fresh request,
    /// preserving FIFO unless an explicit row is named. Only prompts are sent here; command
    /// rows, locked rows and rows being edited stay for the terminal view's own drain, which
    /// has the editor and PTY access this controller does not.
    ///
    /// `query_id` selects a specific row -- used by an explicit override such as "Send now",
    /// which may target a row other than the head and is allowed to interrupt an active stream
    /// on purpose. `None` dispatches the head row in FIFO order, and only once
    /// [`Self::can_dispatch_queued_warp_agent_prompt`] confirms nothing is streaming and native
    /// setup has finished; every automatic trigger goes through that path.
    pub(crate) fn dispatch_queued_warp_agent_prompt(
        &mut self,
        conversation_id: AIConversationId,
        query_id: Option<QueuedQueryId>,
        ctx: &mut ModelContext<Self>,
    ) {
        if query_id.is_none() && !self.can_dispatch_queued_warp_agent_prompt(conversation_id, ctx) {
            return;
        }
        if BlocklistAIHistoryModel::as_ref(ctx)
            .conversation(&conversation_id)
            .is_some_and(|conversation| conversation.has_active_subagent())
        {
            return;
        }
        let queue = QueuedQueryModel::as_ref(ctx);
        let query_id = match query_id {
            Some(query_id) => query_id,
            None => match queue.peek_autofire(conversation_id) {
                Some(AutofireAction::Submit { query_id, .. }) => query_id,
                Some(AutofireAction::ExecuteCommand { .. })
                | Some(AutofireAction::PopFromEditMode { .. })
                | None => return,
            },
        };
        let Some(row) = queue
            .queue(conversation_id)
            .iter()
            .find(|row| row.id() == query_id)
            .cloned()
        else {
            return;
        };
        if row.is_command() {
            return;
        }
        // The send path resolves the row's attachments by id, so it must still be queued.
        self.send_queued_user_query_in_conversation(
            row.text().to_owned(),
            conversation_id,
            None,
            query_id,
            ctx,
        );
        QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
            queue.remove_fired_row(conversation_id, query_id, ctx);
        });
    }
}

#[cfg(test)]
#[path = "startup_queue_tests.rs"]
mod tests;
