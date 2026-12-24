// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The permissions a third-party agent asks its user for.
//!
//! Such an agent (Claude Code or Codex, over ACP) runs its own tools by its own permission rules
//! and asks where those say so. Its question is put to the user as it is, with the agent's own
//! choices, and what the user chooses is what the agent is told. ZapNG's command lists are about
//! its own agent; they come in only while auto-approve answers in the user's place.
//!
//! The question waits in the conversation's action queue like an action of ZapNG's own agent, so
//! the conversation's status, its notifications and the keyboard focus treat it as one. What
//! differs is the end: nothing is executed here.
//!
//! The question stands for as long as the harness holds its [`ExternalQuestion`]. Dropping it,
//! for whatever reason, takes the question off the screen, so one the agent no longer waits on
//! cannot stay there.

use std::path::PathBuf;

use ai::agent::action::{AIAgentActionType, FileEdit};
use ai_types::{AIAgentActionId, AIConversationId, TaskId};
use futures::channel::oneshot;
use warp_cli::agent::Harness;
use warp_core::execution_mode::AppExecutionMode;
use warp_util::path::EscapeChar;
use warpui::{AppContext, EntityId, ModelContext, SingletonEntity};

use super::{BlocklistAIActionEvent, BlocklistAIActionModel, StartedAction};
use crate::ai::agent::AIAgentAction;
use crate::ai::blocklist::permissions::{
    CommandExecutionPermission, CommandExecutionPermissionDeniedReason, FileWritePermission,
    FileWritePermissionDeniedReason,
};
use crate::ai::blocklist::{BlocklistAIHistoryModel, BlocklistAIPermissions, command_blacklist};

/// What an agent's request would do, as far as ZapNG has rules about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExternalEffect {
    RunCommand(String),
    WriteFiles(Vec<PathBuf>),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExternalOptionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
    /// A kind this version does not know. It can be chosen like any other, but is never chosen
    /// in the user's place as an approval or a refusal.
    Unknown,
}

/// One of the answers the agent offers, in its own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalPermissionOption {
    pub id: String,
    pub name: String,
    pub kind: ExternalOptionKind,
}

/// A change to one file the agent asks about. Its texts may be the changed part alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalFileChange {
    pub path: String,
    /// The text before, `None` for a new file, and after. `None` when the agent named the file
    /// without saying what changes.
    pub texts: Option<(Option<String>, String)>,
}

/// What the question is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExternalSubject {
    Command(String),
    Files(Vec<ExternalFileChange>),
    Plan(String),
    /// The input of any other tool, one parameter to a line. Empty when it has none.
    Input(String),
}

/// A permission a third-party agent asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalPermissionRequest {
    pub agent: Harness,
    /// The agent's title for what it wants to do.
    pub title: String,
    pub subject: ExternalSubject,
    /// What the agent says about it. Empty when it says nothing.
    pub note: String,
    pub effect: ExternalEffect,
    /// In the agent's order.
    pub options: Vec<ExternalPermissionOption>,
}

/// The answer to an [`ExternalPermissionRequest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExternalAnswer {
    /// One of the agent's options.
    Chosen(ExternalPermissionOption),
    /// Turned down without choosing one of them.
    Refused,
}

impl ExternalAnswer {
    pub(crate) fn is_refusal(&self) -> bool {
        match self {
            Self::Chosen(option) => matches!(
                option.kind,
                ExternalOptionKind::RejectOnce | ExternalOptionKind::RejectAlways
            ),
            Self::Refused => true,
        }
    }
}

/// Whether a request needs the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExternalPermissionVerdict {
    Ask,
    /// Auto-approve chooses this option.
    Approve(ExternalPermissionOption),
    /// One of ZapNG's own rules stands against auto-approving it.
    Refuse {
        reason: &'static str,
    },
}

/// Decides on a request in the conversation `conversation_id`, or in none that ZapNG knows of.
///
/// The agent has followed its own rules before it asked, so the question goes to the user. Only
/// auto-approve, or a run that nobody attends, answers it here, and then ZapNG's command lists and
/// its protected files hold as they do for its own agent.
pub(crate) fn external_permission_verdict(
    conversation_id: Option<&AIConversationId>,
    effect: &ExternalEffect,
    options: &[ExternalPermissionOption],
    escape_char: EscapeChar,
    terminal_view_id: EntityId,
    ctx: &AppContext,
) -> ExternalPermissionVerdict {
    let is_unattended = AppExecutionMode::as_ref(ctx).is_autonomous();
    let is_auto_approving = conversation_id
        .and_then(|id| BlocklistAIHistoryModel::as_ref(ctx).conversation(id))
        .is_some_and(|conversation| conversation.autoexecute_any_action());
    if !is_unattended && !is_auto_approving {
        return ExternalPermissionVerdict::Ask;
    }

    if let Some(conversation_id) = conversation_id {
        match effect {
            ExternalEffect::RunCommand(command) => {
                if command_blacklist::is_blacklisted(command, escape_char, ctx) {
                    return ExternalPermissionVerdict::Refuse {
                        reason: "the command is on the command deny list",
                    };
                }
                let is_on_ask_list = matches!(
                    BlocklistAIPermissions::as_ref(ctx).can_autoexecute_command(
                        conversation_id,
                        command,
                        escape_char,
                        false,
                        None,
                        Some(terminal_view_id),
                        ctx,
                    ),
                    CommandExecutionPermission::Denied(
                        CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                    )
                );
                if is_on_ask_list {
                    return if is_unattended {
                        ExternalPermissionVerdict::Refuse {
                            reason: "the command is on the command ask list and nobody can \
                                     approve it in an unattended run",
                        }
                    } else {
                        ExternalPermissionVerdict::Ask
                    };
                }
            }
            ExternalEffect::WriteFiles(paths) => {
                if writes_protected_file(conversation_id, paths, terminal_view_id, ctx) {
                    return ExternalPermissionVerdict::Refuse {
                        reason: "the path is a protected configuration file",
                    };
                }
            }
            ExternalEffect::Other => {}
        }
    }

    // The narrowest approval, since an agent told "always" stops asking, and auto-approve could
    // not be turned off again.
    let option_of = |kind| options.iter().find(|option| option.kind == kind);
    if let Some(option) = option_of(ExternalOptionKind::AllowOnce) {
        return ExternalPermissionVerdict::Approve(option.clone());
    }
    if !is_unattended {
        return ExternalPermissionVerdict::Ask;
    }
    // With nobody to ask, anything the agent did offer keeps the run going.
    match option_of(ExternalOptionKind::AllowAlways).or(options.first()) {
        Some(option) => ExternalPermissionVerdict::Approve(option.clone()),
        None => ExternalPermissionVerdict::Refuse {
            reason: "the agent offers no choices",
        },
    }
}

/// Whether one of `paths` is a configuration file that ZapNG lets no agent write unasked.
pub(crate) fn writes_protected_file(
    conversation_id: &AIConversationId,
    paths: &[PathBuf],
    terminal_view_id: EntityId,
    ctx: &AppContext,
) -> bool {
    matches!(
        BlocklistAIPermissions::as_ref(ctx).can_write_files(
            conversation_id,
            paths,
            Some(terminal_view_id),
            ctx,
        ),
        FileWritePermission::Denied(FileWritePermissionDeniedReason::ProtectedPath)
    )
}

/// A question put to the user, held by the harness that waits for the answer. Dropping it
/// withdraws the question.
pub(crate) struct ExternalQuestion {
    /// Resolves to the answer, or fails when the question went away without one (its
    /// conversation was cancelled or closed).
    pub answer: oneshot::Receiver<ExternalAnswer>,
    _held: oneshot::Sender<()>,
}

/// The asking side of an [`ExternalQuestion`].
pub(crate) struct ExternalAsker {
    pub answer: oneshot::Sender<ExternalAnswer>,
    /// Resolves once the question has been dropped.
    pub withdrawn: oneshot::Receiver<()>,
}

impl ExternalQuestion {
    pub(crate) fn new() -> (Self, ExternalAsker) {
        let (answer_tx, answer_rx) = oneshot::channel();
        let (held_tx, held_rx) = oneshot::channel();
        (
            Self {
                answer: answer_rx,
                _held: held_tx,
            },
            ExternalAsker {
                answer: answer_tx,
                withdrawn: held_rx,
            },
        )
    }
}

/// An action in the queue that stands for a third-party agent's question.
pub(super) struct ExternalApproval {
    request: ExternalPermissionRequest,
    escape_char: EscapeChar,
    answer: oneshot::Sender<ExternalAnswer>,
    /// The user has been told of it.
    is_shown: bool,
}

/// The action that stands for `request` in the queue, of the kind whose tool it asks about.
fn stand_in_action(request: &ExternalPermissionRequest) -> AIAgentActionType {
    match &request.subject {
        ExternalSubject::Command(command) => AIAgentActionType::RequestCommandOutput {
            command: command.clone(),
            is_read_only: None,
            is_risky: None,
            wait_until_completion: false,
            uses_pager: None,
            rationale: None,
            citations: Vec::new(),
        },
        ExternalSubject::Files(changes) => AIAgentActionType::RequestFileEdits {
            file_edits: changes
                .iter()
                .map(|change| FileEdit::Create {
                    file: Some(change.path.clone()),
                    content: None,
                    allow_overwrite: true,
                })
                .collect(),
            title: Some(request.title.clone()),
        },
        ExternalSubject::Plan(_) | ExternalSubject::Input(_) => AIAgentActionType::CallMCPTool {
            server_id: None,
            name: request.title.clone(),
            input: serde_json::Value::Null,
        },
    }
}

impl BlocklistAIActionModel {
    /// Puts `request`, about the tool call the conversation shows as `action_id`, to the user.
    pub(in crate::ai::blocklist) fn ask_external_permission(
        &mut self,
        conversation_id: AIConversationId,
        action_id: AIAgentActionId,
        task_id: TaskId,
        request: ExternalPermissionRequest,
        escape_char: EscapeChar,
        ctx: &mut ModelContext<Self>,
    ) -> ExternalQuestion {
        let (question, asker) = ExternalQuestion::new();
        self.pending_actions
            .entry(conversation_id)
            .or_default()
            .push_back(AIAgentAction {
                id: action_id.clone(),
                task_id,
                requires_result: true,
                action: stand_in_action(&request),
            });
        self.external_approvals.insert(
            action_id.clone(),
            ExternalApproval {
                request,
                escape_char,
                answer: asker.answer,
                is_shown: false,
            },
        );
        ctx.emit(BlocklistAIActionEvent::QueuedAction(action_id.clone()));
        ctx.spawn(asker.withdrawn, move |me, _, ctx| {
            me.withdraw_external_approval(conversation_id, &action_id, ctx);
        });
        self.try_to_execute_available_actions(conversation_id, ctx);
        question
    }

    /// The question `action_id` stands for, while it waits for the user.
    pub(crate) fn external_question(
        &self,
        action_id: &AIAgentActionId,
    ) -> Option<&ExternalPermissionRequest> {
        self.external_approvals
            .get(action_id)
            .map(|approval| &approval.request)
    }

    /// The active conversation's question that waits for the user, by the action it stands for.
    pub(crate) fn external_question_awaiting_user(
        &self,
        app: &AppContext,
    ) -> Option<(&AIAgentActionId, &ExternalPermissionRequest)> {
        let action_id = &self.get_pending_action(app)?.id;
        Some((action_id, self.external_question(action_id)?))
    }

    /// Answers the third-party agent waiting on `action_id`, whose tool call then shows as any
    /// other call that agent makes. `false` for an action that is not waiting for one.
    pub(crate) fn answer_external_question(
        &mut self,
        action_id: &AIAgentActionId,
        answer: ExternalAnswer,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let Some(approval) = self.external_approvals.remove(action_id) else {
            return false;
        };
        let conversation_id = self.pending_actions.iter().find_map(|(id, queue)| {
            queue
                .iter()
                .any(|action| &action.id == action_id)
                .then_some(*id)
        });
        if let Some(conversation_id) = conversation_id {
            self.take_external_action_off_queue(conversation_id, action_id, ctx);
        }
        let is_refusal = answer.is_refusal();
        // The agent stopped waiting at this very moment; nothing is left to answer.
        let _ = approval.answer.send(answer);
        ctx.emit(if is_refusal {
            BlocklistAIActionEvent::ApprovalWithdrawn(action_id.clone())
        } else {
            BlocklistAIActionEvent::ExecutingAction(action_id.clone())
        });
        true
    }

    /// Takes over starting the queued action `action_id` when it stands for a third-party
    /// agent's question. Being told to start it is no answer to that question, which has choices
    /// of its own: it is shown, unless auto-approve answers it. `None` for any other action.
    pub(super) fn start_external_approval(
        &mut self,
        action_id: &AIAgentActionId,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) -> Option<Option<StartedAction>> {
        let approval = self.external_approvals.get_mut(action_id)?;
        let verdict = external_permission_verdict(
            Some(&conversation_id),
            &approval.request.effect,
            &approval.request.options,
            approval.escape_char,
            self.terminal_view_id,
            ctx,
        );
        let answer = match verdict {
            ExternalPermissionVerdict::Ask => {
                if !std::mem::replace(&mut approval.is_shown, true) {
                    let blocked_action = approval.request.title.clone();
                    self.block_on_user(action_id, blocked_action, conversation_id, ctx);
                }
                return Some(None);
            }
            ExternalPermissionVerdict::Approve(option) => ExternalAnswer::Chosen(option),
            ExternalPermissionVerdict::Refuse { reason } => {
                log::warn!("Refusing a third-party agent's request: {reason}");
                ExternalAnswer::Refused
            }
        };
        self.answer_external_question(action_id, answer, ctx);
        Some(Some(StartedAction::Sync))
    }

    /// Answers the open questions that auto-approve, just turned on, now decides on.
    pub(super) fn reconsider_external_approvals(&mut self, ctx: &mut ModelContext<Self>) {
        let asking: Vec<AIConversationId> = self
            .pending_actions
            .iter()
            .filter(|(_, queue)| {
                queue
                    .front()
                    .is_some_and(|action| self.external_approvals.contains_key(&action.id))
            })
            .map(|(conversation_id, _)| *conversation_id)
            .collect();
        for conversation_id in asking {
            self.try_to_execute_available_actions(conversation_id, ctx);
        }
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
