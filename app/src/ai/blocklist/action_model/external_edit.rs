// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The file edits of a third-party agent, which writes the files itself.
//!
//! In the conversation such an edit is the same `RequestFileEdits` action as one ZapNG's own
//! agent asks for, but there is nothing left to accept, refine or apply. One conversation can
//! hold turns of both, also after it was saved and opened again, so what tells them apart is part
//! of the action itself: its id.

use ai::agent::action::{AIAgentActionType, FileEdit};
use ai::diff_validation::ParsedDiff;
use ai_types::AIAgentActionId;
use uuid::Uuid;
use warpui::ModelContext;

use super::{BlocklistAIActionEvent, BlocklistAIActionModel};
use crate::ai::agent::AIAgentAction;

/// No id that ZapNG's agent or a model provider gives an action starts with this.
const EXTERNAL_ACTION_PREFIX: &str = "acp-";

/// A new id for a tool call of a third-party agent. Providers take ids of up to 40 letters,
/// digits, `-` and `_`, which matters once ZapNG's own agent goes on with the conversation.
pub(crate) fn new_external_action_id() -> String {
    format!("{EXTERNAL_ACTION_PREFIX}{}", Uuid::new_v4().simple())
}

/// Whether `id` is that of a tool call a third-party agent ran.
pub(crate) fn is_external_action(id: &AIAgentActionId) -> bool {
    id.to_string().starts_with(EXTERNAL_ACTION_PREFIX)
}

/// What a third-party agent does to one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExternalEditKind {
    Edited,
    Created,
    Deleted,
    Moved,
}

/// A file a third-party agent changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalFileEdit {
    pub kind: ExternalEditKind,
    /// Where the file is, or was before it was deleted.
    pub path: String,
    /// Where a moved file was before.
    pub moved_from: Option<String>,
    /// The changed places, as the text before and after. Empty when the agent did not say what
    /// changes.
    pub changes: Vec<(String, String)>,
}

/// The files that `edits` change, each once.
pub(crate) fn external_file_edits(edits: &[FileEdit]) -> Vec<ExternalFileEdit> {
    let mut files: Vec<ExternalFileEdit> = Vec::new();
    let mut add = |kind, path: &str, moved_from: Option<&String>, changes: Vec<_>| {
        let changes = changes
            .into_iter()
            .filter(|(old, new): &(String, String)| old != new);
        match files.iter_mut().find(|file| file.path == path) {
            Some(file) => {
                if kind != ExternalEditKind::Edited {
                    file.kind = kind;
                }
                file.changes.extend(changes);
            }
            None => files.push(ExternalFileEdit {
                kind,
                path: path.to_owned(),
                moved_from: moved_from.cloned(),
                changes: changes.collect(),
            }),
        }
    };
    for edit in edits {
        let Some(path) = edit.file() else {
            continue;
        };
        match edit {
            FileEdit::Edit(ParsedDiff::StrReplaceEdit {
                search, replace, ..
            }) => {
                let change = (
                    search.clone().unwrap_or_default(),
                    replace.clone().unwrap_or_default(),
                );
                add(ExternalEditKind::Edited, path, None, vec![change]);
            }
            FileEdit::Edit(ParsedDiff::V4AEdit {
                file,
                move_to,
                hunks,
            }) => {
                let changes = hunks
                    .iter()
                    .map(|hunk| (hunk.old.clone(), hunk.new.clone()))
                    .collect();
                match move_to {
                    Some(target) => {
                        add(ExternalEditKind::Moved, target, file.as_ref(), changes);
                    }
                    None => add(ExternalEditKind::Edited, path, None, changes),
                }
            }
            FileEdit::Create { content, .. } => {
                let change = (String::new(), content.clone().unwrap_or_default());
                add(ExternalEditKind::Created, path, None, vec![change]);
            }
            FileEdit::Delete { .. } => add(ExternalEditKind::Deleted, path, None, Vec::new()),
        }
    }
    files
}

impl BlocklistAIActionModel {
    /// Tells the conversation's views that `action` now says something else about what its edit
    /// changes.
    pub(in crate::ai::blocklist) fn announce_amended_edit(
        &mut self,
        action: AIAgentAction,
        ctx: &mut ModelContext<Self>,
    ) {
        if let AIAgentActionType::RequestFileEdits { file_edits, .. } = action.action {
            ctx.emit(BlocklistAIActionEvent::ExternalEditAmended {
                action_id: action.id,
                file_edits,
            });
        }
    }
}

#[cfg(test)]
#[path = "external_edit_tests.rs"]
mod tests;
