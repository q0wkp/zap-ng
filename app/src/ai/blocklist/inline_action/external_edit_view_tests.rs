// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;

use ai_types::TaskId;

use super::*;
use crate::ai::agent::AIAgentActionResult;

fn finished(result: AIAgentActionResultType) -> Option<AIActionStatus> {
    Some(AIActionStatus::Finished(Arc::new(AIAgentActionResult {
        id: AIAgentActionId::from("acp-1".to_owned()),
        task_id: TaskId::new("task".to_owned()),
        result,
    })))
}

#[test]
fn only_a_successful_result_looks_done() {
    let edits = |result| finished(AIAgentActionResultType::RequestFileEdits(result));
    let success = RequestFileEditsResult::Success {
        diff: String::new(),
        updated_files: Vec::new(),
        deleted_files: Vec::new(),
        lines_added: 0,
        lines_removed: 0,
        notes: Vec::new(),
    };
    assert_eq!(progress_of(edits(success), false), Progress::Done);
    let failure = RequestFileEditsResult::DiffApplicationFailed {
        error: " Not found\n".to_owned(),
    };
    assert_eq!(
        progress_of(edits(failure), false),
        Progress::Failed("Not found".to_owned())
    );
    assert_eq!(
        progress_of(edits(RequestFileEditsResult::Cancelled), false),
        Progress::Cancelled
    );
}

#[test]
fn an_edit_without_a_result_runs_only_while_its_conversation_does() {
    assert_eq!(progress_of(None, false), Progress::Running);
    assert_eq!(progress_of(None, true), Progress::Cancelled);
}

#[test]
fn a_name_opens_a_file_only_where_there_is_one() {
    use ExternalEditKind::{Created, Deleted, Edited, Moved};
    let failed = Progress::Failed(String::new());
    for kind in [Edited, Created, Moved] {
        assert!(opens_file(kind, &Progress::Done));
    }
    assert!(opens_file(Edited, &failed));
    for kind in [Created, Moved, Deleted] {
        assert!(!opens_file(kind, &failed));
    }
    assert!(!opens_file(Deleted, &Progress::Done));
}
