// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Actions the user declined, and the tool result that tells the model so.
//!
//! A cancelled action's result type carries no reason: an action the user rejected and one
//! cancelled because a command went long-running are the same `Cancelled` value. The reason is
//! only on the action model's `FinishedAction` event, so the controller records the declined
//! ones here and looks them up when it writes the tool result into the conversation's history.

use std::collections::{HashMap, HashSet};

use ai_types::{AIAgentActionId, AIConversationId};

use crate::ai::agent::CancellationReason;

/// What the model gets as the result of a tool call the user rejected or stopped. Sent on every
/// such call, so it stays this short; the `tool_declined` section of the system prompt says what
/// to do about it.
pub const DECLINED_BY_USER_RESULT: &str = r#"{"status":"declined_by_user"}"#;

/// The actions of each conversation that the user declined: cancelled by the user's own hand
/// (the reject button of an action's card, or stopping the agent), not by a follow-up, a revert
/// or the program itself.
#[derive(Debug, Default)]
pub struct DeclinedActions {
    by_conversation: HashMap<AIConversationId, HashSet<AIAgentActionId>>,
}

impl DeclinedActions {
    /// Records `action_id` when it finished because the user cancelled it.
    pub fn observe_finished_action(
        &mut self,
        conversation_id: AIConversationId,
        action_id: &AIAgentActionId,
        cancellation_reason: Option<CancellationReason>,
    ) {
        if cancellation_reason.is_some_and(|reason| reason.is_manually_cancelled()) {
            self.by_conversation
                .entry(conversation_id)
                .or_default()
                .insert(action_id.clone());
        }
    }

    pub fn contains(&self, conversation_id: AIConversationId, action_id: &AIAgentActionId) -> bool {
        self.by_conversation
            .get(&conversation_id)
            .is_some_and(|actions| actions.contains(action_id))
    }

    /// Drops what was recorded for a conversation, once its results are in its history.
    pub fn forget_conversation(&mut self, conversation_id: AIConversationId) {
        self.by_conversation.remove(&conversation_id);
    }
}

#[cfg(test)]
#[path = "declined_tests.rs"]
mod tests;
