// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The question whether a third-party agent may run a command on the command ask list.
//!
//! Such an agent (Claude Code or Codex, over ACP) runs its own commands and only asks for
//! permission. The command is put into the conversation's action queue like one of ZapNG's own
//! agent, so the same card asks about it, with the same memory of the pane behind it. What
//! differs is the end: an approved command is not executed here, the agent is told to go on.
//!
//! The question stands for as long as the harness holds its [`ExternalCommandQuestion`]. Dropping
//! it, for whatever reason, takes the card's buttons away, so a question the agent no longer
//! waits on cannot stay on the screen.

use ai::agent::action::AIAgentActionType;
use ai_types::{AIAgentActionId, AIConversationId, TaskId};
use futures::channel::oneshot;
use warp_util::path::EscapeChar;
use warpui::{AppContext, EntityId, ModelContext, SingletonEntity};

use super::{BlocklistAIActionEvent, BlocklistAIActionModel, NotExecutedReason, StartedAction};
use crate::ai::agent::AIAgentAction;
use crate::ai::blocklist::permissions::{
    CommandExecutionPermission, CommandExecutionPermissionDeniedReason,
};
use crate::ai::blocklist::{BlocklistAIHistoryModel, BlocklistAIPermissions, command_blacklist};

/// What the user's command lists say about a command of a third-party agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExternalCommandVerdict {
    /// Neither the deny list nor the ask list stops it. Every other reason ZapNG's own agent
    /// would ask for is left to the third-party agent's own permission settings.
    Allowed,
    /// On the ask list, and no matching entry is remembered for the pane.
    Ask,
    /// On the deny list.
    Denied,
}

pub(crate) fn external_command_verdict(
    conversation_id: &AIConversationId,
    command: &str,
    escape_char: EscapeChar,
    terminal_view_id: EntityId,
    ctx: &AppContext,
) -> ExternalCommandVerdict {
    if command_blacklist::is_blacklisted(command, escape_char, ctx) {
        return ExternalCommandVerdict::Denied;
    }
    match BlocklistAIPermissions::as_ref(ctx).can_autoexecute_command(
        conversation_id,
        command,
        escape_char,
        false,
        None,
        Some(terminal_view_id),
        ctx,
    ) {
        CommandExecutionPermission::Denied(
            CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted,
        ) => ExternalCommandVerdict::Ask,
        CommandExecutionPermission::Denied(_) | CommandExecutionPermission::Allowed(_) => {
            ExternalCommandVerdict::Allowed
        }
    }
}

/// A question put to the user, held by the harness that waits for the answer. Dropping it
/// withdraws the question.
pub(crate) struct ExternalCommandQuestion {
    /// Resolves to whether the command may run, or fails when the question went away without an
    /// answer (its conversation was cancelled or closed).
    pub answer: oneshot::Receiver<bool>,
    _held: oneshot::Sender<()>,
}

/// The asking side of an [`ExternalCommandQuestion`].
pub(crate) struct ExternalCommandAsker {
    pub answer: oneshot::Sender<bool>,
    /// Resolves once the question has been dropped.
    pub withdrawn: oneshot::Receiver<()>,
}

impl ExternalCommandQuestion {
    pub(crate) fn new() -> (Self, ExternalCommandAsker) {
        let (answer_tx, answer_rx) = oneshot::channel();
        let (held_tx, held_rx) = oneshot::channel();
        (
            Self {
                answer: answer_rx,
                _held: held_tx,
            },
            ExternalCommandAsker {
                answer: answer_tx,
                withdrawn: held_rx,
            },
        )
    }
}

/// An action in the queue that a third-party agent waits to be allowed to run.
pub(super) struct ExternalApproval {
    answer: oneshot::Sender<bool>,
    escape_char: EscapeChar,
}

impl BlocklistAIActionModel {
    /// Asks the user whether a third-party agent may run `command`, which the conversation
    /// already shows as the action `action_id`.
    pub(in crate::ai::blocklist) fn ask_about_external_command(
        &mut self,
        conversation_id: AIConversationId,
        action_id: AIAgentActionId,
        task_id: TaskId,
        command: String,
        escape_char: EscapeChar,
        ctx: &mut ModelContext<Self>,
    ) -> ExternalCommandQuestion {
        let (question, asker) = ExternalCommandQuestion::new();
        self.external_approvals.insert(
            action_id.clone(),
            ExternalApproval {
                answer: asker.answer,
                escape_char,
            },
        );
        self.pending_actions
            .entry(conversation_id)
            .or_default()
            .push_back(AIAgentAction {
                id: action_id.clone(),
                task_id,
                requires_result: true,
                action: AIAgentActionType::RequestCommandOutput {
                    command,
                    is_read_only: None,
                    is_risky: None,
                    wait_until_completion: false,
                    uses_pager: None,
                    rationale: None,
                    citations: Vec::new(),
                },
            });
        ctx.emit(BlocklistAIActionEvent::QueuedAction(action_id.clone()));
        ctx.spawn(asker.withdrawn, move |me, _, ctx| {
            me.withdraw_external_approval(conversation_id, &action_id, ctx);
        });
        self.try_to_execute_available_actions(conversation_id, ctx);
        question
    }

    /// Whether `action_id` waits for the user on behalf of a third-party agent, which runs the
    /// command itself, exactly as it asked for it.
    pub fn is_external_approval(&self, action_id: &AIAgentActionId) -> bool {
        self.external_approvals.contains_key(action_id)
    }

    /// The active conversation's action that waits for the user on behalf of a third-party agent.
    pub fn external_approval_awaiting_user(&self, app: &AppContext) -> Option<&AIAgentActionId> {
        self.get_pending_action(app)
            .map(|action| &action.id)
            .filter(|action_id| self.is_external_approval(action_id))
    }

    /// Takes over starting the queued action `action_id` when it belongs to a third-party agent:
    /// allowed (by the user, or because the lists stopped asking about it meanwhile), the agent
    /// is told to run it. `None` for any other action.
    pub(super) fn start_external_approval(
        &mut self,
        action_id: &AIAgentActionId,
        conversation_id: AIConversationId,
        is_user_initiated: bool,
        ctx: &mut ModelContext<Self>,
    ) -> Option<Option<StartedAction>> {
        let escape_char = self.external_approvals.get(action_id)?.escape_char;
        let action = self
            .pending_actions
            .get(&conversation_id)?
            .iter()
            .find(|action| &action.id == action_id)?
            .clone();
        let AIAgentActionType::RequestCommandOutput { command, .. } = &action.action else {
            return None;
        };
        let verdict = external_command_verdict(
            &conversation_id,
            command,
            escape_char,
            self.terminal_view_id,
            ctx,
        );
        let started = match verdict {
            // The entry was put on the deny list while the question was open.
            ExternalCommandVerdict::Denied => {
                self.answer_external_approval(conversation_id, action_id, false, ctx);
                None
            }
            ExternalCommandVerdict::Ask if !is_user_initiated => {
                self.handle_not_executed_action(
                    &action,
                    NotExecutedReason::NeedsConfirmation,
                    conversation_id,
                    ctx,
                );
                None
            }
            ExternalCommandVerdict::Ask | ExternalCommandVerdict::Allowed => {
                self.answer_external_approval(conversation_id, action_id, true, ctx);
                Some(StartedAction::Sync)
            }
        };
        Some(started)
    }

    /// Answers the third-party agent waiting on `action_id`, whose command then shows as any
    /// other command that agent runs. `false` for an action that is not waiting for one.
    pub(super) fn answer_external_approval(
        &mut self,
        conversation_id: AIConversationId,
        action_id: &AIAgentActionId,
        allowed: bool,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let Some(approval) = self.external_approvals.remove(action_id) else {
            return false;
        };
        self.take_external_action_off_queue(conversation_id, action_id, ctx);
        // The agent stopped waiting at this very moment; nothing is left to answer.
        let _ = approval.answer.send(allowed);
        ctx.emit(if allowed {
            BlocklistAIActionEvent::ExecutingAction(action_id.clone())
        } else {
            BlocklistAIActionEvent::ApprovalWithdrawn(action_id.clone())
        });
        true
    }

    /// Takes back the question about `action_id`, if it is still open.
    pub(super) fn withdraw_external_approval(
        &mut self,
        conversation_id: AIConversationId,
        action_id: &AIAgentActionId,
        ctx: &mut ModelContext<Self>,
    ) {
        if self.external_approvals.remove(action_id).is_none() {
            return;
        }
        self.take_external_action_off_queue(conversation_id, action_id, ctx);
        ctx.emit(BlocklistAIActionEvent::ApprovalWithdrawn(action_id.clone()));
    }

    /// The conversation goes on with the agent's turn, unless something else has settled its
    /// status since the question was asked.
    fn take_external_action_off_queue(
        &mut self,
        conversation_id: AIConversationId,
        action_id: &AIAgentActionId,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(queue) = self.pending_actions.get_mut(&conversation_id) {
            queue.retain(|action| &action.id != action_id);
        }
        if BlocklistAIHistoryModel::as_ref(ctx)
            .conversation(&conversation_id)
            .is_some_and(|conversation| conversation.status().is_blocked())
        {
            self.update_conversation_in_progress_status(conversation_id, ctx);
        }
    }
}

#[cfg(test)]
#[path = "external_approval_tests.rs"]
mod tests;
