//! Applies Warp's agent permission policy to the requests an ACP agent makes of its client:
//! `session/request_permission` and the `fs/*` methods.
//!
//! The agent has permission settings of its own, so what the native executor would ask the user
//! about by its own settings is allowed here, and the policy's verdict is logged instead. What
//! the user has said of every agent holds: a command on the command deny list and a write to a
//! protected file are refused, and a command on the ask list is put to the user in the
//! conversation, or refused in an unattended run, where nobody can answer.
use std::path::PathBuf;

use warp_core::execution_mode::AppExecutionMode;
use warp_util::path::EscapeChar;
use warpui::{AppContext, EntityId, SingletonEntity};

use super::mapping::{command_from_raw_input, first_diff, path_from_raw_input};
use super::protocol::{ToolCallFields, ToolKind};
use crate::ai::blocklist::{
    BlocklistAIController, BlocklistAIPermissions, ExternalCommandVerdict, FileWritePermission,
    FileWritePermissionDeniedReason, external_command_verdict,
};

/// Something the agent wants to do that Warp's permission policy has an opinion on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PolicyRequest {
    Execute { command: String },
    WriteFiles { paths: Vec<PathBuf> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PolicyDecision {
    Allow,
    /// The user decides whether `command` runs.
    Ask {
        command: String,
    },
    Deny {
        reason: String,
    },
}

impl PolicyRequest {
    /// The policy-relevant part of a tool call the agent asked permission for, if any. The
    /// agent chooses which fields to include, so paths are gathered from every place it may
    /// have put them.
    pub(super) fn for_tool_call(call: &ToolCallFields) -> Option<Self> {
        // An agent may leave the kind out of a request about a call it announced before; the
        // command alone then says what it is.
        let Some(kind) = call.kind else {
            return command_from_raw_input(call.raw_input.as_ref(), Some(ToolKind::Execute), "")
                .map(|command| Self::Execute { command });
        };
        match kind {
            ToolKind::Execute => {
                let title = call.title.as_deref().unwrap_or_default();
                command_from_raw_input(call.raw_input.as_ref(), call.kind, title)
                    .map(|command| Self::Execute { command })
            }
            ToolKind::Edit | ToolKind::Delete | ToolKind::Move => {
                let mut paths: Vec<PathBuf> = call
                    .locations
                    .iter()
                    .flatten()
                    .map(|location| PathBuf::from(&location.path))
                    .collect();
                if let Some((path, _, _)) = first_diff(call.content.as_deref()) {
                    paths.push(PathBuf::from(path));
                }
                if let Some(path) = path_from_raw_input(call.raw_input.as_ref()) {
                    paths.push(PathBuf::from(path));
                }
                paths.retain(|path| !path.as_os_str().is_empty());
                paths.dedup();
                (!paths.is_empty()).then_some(Self::WriteFiles { paths })
            }
            ToolKind::Read
            | ToolKind::Search
            | ToolKind::Think
            | ToolKind::Fetch
            | ToolKind::SwitchMode
            | ToolKind::Other
            | ToolKind::Unknown => None,
        }
    }

    pub(super) fn write(path: &str) -> Self {
        Self::WriteFiles {
            paths: vec![PathBuf::from(path)],
        }
    }

    /// Evaluates against the permissions that apply to `controller`'s bound native
    /// conversation, which is the one the agent's turn is rendered through.
    pub(super) fn evaluate(
        &self,
        controller: &BlocklistAIController,
        terminal_view_id: EntityId,
        escape_char: EscapeChar,
        ctx: &AppContext,
    ) -> PolicyDecision {
        let Some(conversation_id) = controller.native_prompt_conversation_id() else {
            log::warn!("No native conversation bound while checking an ACP request; allowing");
            return PolicyDecision::Allow;
        };
        let permissions = BlocklistAIPermissions::as_ref(ctx);
        match self {
            Self::Execute { command } => match external_command_verdict(
                &conversation_id,
                command,
                escape_char,
                terminal_view_id,
                ctx,
            ) {
                ExternalCommandVerdict::Denied => PolicyDecision::Deny {
                    reason: "the command is on the command deny list".to_owned(),
                },
                ExternalCommandVerdict::Ask if AppExecutionMode::as_ref(ctx).is_autonomous() => {
                    PolicyDecision::Deny {
                        reason: "the command is on the command ask list and nobody can approve it \
                                 in an unattended run"
                            .to_owned(),
                    }
                }
                ExternalCommandVerdict::Ask => PolicyDecision::Ask {
                    command: command.clone(),
                },
                ExternalCommandVerdict::Allowed => PolicyDecision::Allow,
            },
            Self::WriteFiles { paths } => match permissions.can_write_files(
                &conversation_id,
                paths,
                Some(terminal_view_id),
                ctx,
            ) {
                FileWritePermission::Denied(FileWritePermissionDeniedReason::ProtectedPath) => {
                    PolicyDecision::Deny {
                        reason: "the path is a protected configuration file".to_owned(),
                    }
                }
                FileWritePermission::Denied(reason) => {
                    log::info!(
                        "ACP agent file write would need approval from ZapNG's own agent \
                         (reason={reason:?}); leaving it to the agent's own settings"
                    );
                    PolicyDecision::Allow
                }
                FileWritePermission::Allowed(_) => PolicyDecision::Allow,
            },
        }
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
