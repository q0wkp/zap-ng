// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::super::state::CompletedCompaction;
use super::*;

fn state_with_summary(assistant_msg_id: &str, auto: bool) -> CompactionState {
    let mut state = CompactionState::default();
    state.push_completed(CompletedCompaction {
        user_msg_id: "user".to_string(),
        assistant_msg_id: assistant_msg_id.to_string(),
        head_message_ids: Vec::new(),
        tail_start_id: None,
        summary_text: Some("summary".to_string()),
        auto,
        overflow: auto,
    });
    state
}

#[test]
fn completed_compaction_names_its_trigger() {
    let manual = state_with_summary("a1", false);
    let auto = state_with_summary("a1", true);
    assert_eq!(
        SummaryMarker::for_message(Some(&manual), "a1", true, false),
        Some(SummaryMarker::Compacted(CompactionTrigger::Manual))
    );
    // A restored conversation has no summarize request left in the exchange.
    assert_eq!(
        SummaryMarker::for_message(Some(&auto), "a1", false, false),
        Some(SummaryMarker::Compacted(CompactionTrigger::Auto))
    );
}

#[test]
fn summarize_answer_before_the_compaction_completes() {
    let state = CompactionState::default();
    assert_eq!(
        SummaryMarker::for_message(Some(&state), "a1", true, true),
        Some(SummaryMarker::Compacting)
    );
    assert_eq!(
        SummaryMarker::for_message(Some(&state), "a1", true, false),
        Some(SummaryMarker::Stopped)
    );
    assert_eq!(
        SummaryMarker::for_message(None, "a1", true, true),
        Some(SummaryMarker::Compacting)
    );
}

#[test]
fn other_messages_are_not_summaries() {
    let state = state_with_summary("a1", false);
    assert_eq!(
        SummaryMarker::for_message(Some(&state), "a2", false, false),
        None
    );
    assert_eq!(SummaryMarker::for_message(None, "a2", false, true), None);
}
