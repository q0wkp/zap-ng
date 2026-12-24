//! Decides on the requests an ACP agent makes of its client: `session/request_permission` and
//! `fs/write_text_file`.
//!
//! The agent follows permission rules of its own and asks where those say so. What it asks goes
//! to the user as it is, and the user's choice is the answer. Auto-approve answers in the user's
//! place, and so does an unattended run, where nobody can; then ZapNG's command lists and its
//! protected files hold for the agent as well (see [`external_permission_verdict`]).
//!
//! `fs/write_text_file` carries no question. The agent has decided by its own rules before it
//! writes, so only a write to a protected file is refused.
use std::path::PathBuf;

use warp_util::path::EscapeChar;
use warpui::{AppContext, EntityId};

use super::mapping::{command_from_raw_input, diffs, path_from_raw_input};
use super::protocol::{
    PermissionOption, PermissionOptionKind, PermissionOutcome, ToolCallFields, ToolKind,
};
use crate::ai::blocklist::{
    BlocklistAIController, ExternalAnswer, ExternalEffect, ExternalOptionKind,
    ExternalPermissionOption, ExternalPermissionVerdict, external_permission_verdict,
    writes_protected_file,
};

/// What the tool call the agent asks about would do, as far as ZapNG has rules about it. The
/// agent chooses which fields to include, so paths are gathered from every place it may have put
/// them.
pub(super) fn effect_of(call: &ToolCallFields) -> ExternalEffect {
    // An agent may leave the kind out of a request about a call it announced before; the command
    // or the diff alone then says what it is.
    let changes = diffs(call.content.as_deref());
    let kind = call.kind.unwrap_or(if changes.is_empty() {
        ToolKind::Execute
    } else {
        ToolKind::Edit
    });
    match kind {
        ToolKind::Execute => {
            let title = match call.kind {
                Some(_) => call.title.as_deref().unwrap_or_default(),
                None => "",
            };
            command_from_raw_input(call.raw_input.as_ref(), Some(kind), title)
                .map_or(ExternalEffect::Other, ExternalEffect::RunCommand)
        }
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => {
            let mut paths: Vec<PathBuf> = call
                .locations
                .iter()
                .flatten()
                .map(|location| PathBuf::from(&location.path))
                .collect();
            paths.extend(changes.into_iter().map(|(path, _, _)| PathBuf::from(path)));
            paths.extend(path_from_raw_input(call.raw_input.as_ref()).map(PathBuf::from));
            paths.retain(|path| !path.as_os_str().is_empty());
            paths.dedup();
            if paths.is_empty() {
                ExternalEffect::Other
            } else {
                ExternalEffect::WriteFiles(paths)
            }
        }
        ToolKind::Read
        | ToolKind::Search
        | ToolKind::Think
        | ToolKind::Fetch
        | ToolKind::SwitchMode
        | ToolKind::Other
        | ToolKind::Unknown => ExternalEffect::Other,
    }
}

/// The agent's options as the user is offered them: in its order and its words. One it left
/// unnamed goes by its id.
pub(super) fn options_of(options: Vec<PermissionOption>) -> Vec<ExternalPermissionOption> {
    options
        .into_iter()
        .map(|option| ExternalPermissionOption {
            name: if option.name.trim().is_empty() {
                option.option_id.clone()
            } else {
                option.name
            },
            id: option.option_id,
            kind: match option.kind {
                PermissionOptionKind::AllowOnce => ExternalOptionKind::AllowOnce,
                PermissionOptionKind::AllowAlways => ExternalOptionKind::AllowAlways,
                PermissionOptionKind::RejectOnce => ExternalOptionKind::RejectOnce,
                PermissionOptionKind::RejectAlways => ExternalOptionKind::RejectAlways,
                PermissionOptionKind::Unknown => ExternalOptionKind::Unknown,
            },
        })
        .collect()
}

/// Decides on a request in `controller`'s bound native conversation, which is the one the
/// agent's turn is rendered through.
pub(super) fn verdict(
    controller: &BlocklistAIController,
    effect: &ExternalEffect,
    options: &[ExternalPermissionOption],
    terminal_view_id: EntityId,
    escape_char: EscapeChar,
    ctx: &AppContext,
) -> ExternalPermissionVerdict {
    external_permission_verdict(
        controller.native_prompt_conversation_id().as_ref(),
        effect,
        options,
        escape_char,
        terminal_view_id,
        ctx,
    )
}

/// Whether a write the agent asks its client to make must be refused.
pub(super) fn refuses_write(
    controller: &BlocklistAIController,
    path: PathBuf,
    terminal_view_id: EntityId,
    ctx: &AppContext,
) -> bool {
    controller
        .native_prompt_conversation_id()
        .is_some_and(|id| writes_protected_file(&id, &[path], terminal_view_id, ctx))
}

/// What the agent is told. A refusal without a choice takes its narrowest "reject" option, never
/// one that allows, and no answer at all (`None`) tells it that nobody decides any more.
pub(super) fn outcome_of(
    answer: Option<ExternalAnswer>,
    options: &[ExternalPermissionOption],
) -> PermissionOutcome {
    let chosen = match answer {
        Some(ExternalAnswer::Chosen(option)) => Some(option.id),
        Some(ExternalAnswer::Refused) => [
            ExternalOptionKind::RejectOnce,
            ExternalOptionKind::RejectAlways,
        ]
        .into_iter()
        .find_map(|kind| options.iter().find(|option| option.kind == kind))
        .map(|option| option.id.clone()),
        None => None,
    };
    match chosen {
        Some(option_id) => PermissionOutcome::Selected { option_id },
        None => PermissionOutcome::Cancelled,
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
