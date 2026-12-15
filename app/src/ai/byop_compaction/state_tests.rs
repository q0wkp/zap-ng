// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn cc(uid: &str, aid: &str, auto: bool) -> CompletedCompaction {
    CompletedCompaction {
        user_msg_id: uid.to_string(),
        assistant_msg_id: aid.to_string(),
        head_message_ids: Vec::new(),
        tail_start_id: None,
        summary_text: Some(format!("summary-{aid}")),
        auto,
        overflow: false,
    }
}

#[test]
fn push_completed_marks_both_messages() {
    let mut s = CompactionState::default();
    s.push_completed(cc("u1", "a1", true));
    assert!(s.marker("u1").unwrap().compaction_trigger == Some(CompactionTrigger::Auto));
    assert!(s.marker("a1").unwrap().is_summary);
}

#[test]
fn previous_summary_returns_last() {
    let mut s = CompactionState::default();
    s.push_completed(cc("u1", "a1", false));
    s.push_completed(cc("u2", "a2", false));
    assert_eq!(s.previous_summary(), Some("summary-a2"));
}

#[test]
fn hidden_message_ids_covers_all_completed() {
    let mut s = CompactionState::default();
    s.push_completed(cc("u1", "a1", false));
    s.push_completed(cc("u2", "a2", false));
    let h = s.hidden_message_ids();
    assert!(h.contains("u1"));
    assert!(h.contains("a1"));
    assert!(h.contains("u2"));
    assert!(h.contains("a2"));
    assert_eq!(h.len(), 4);
}

#[test]
fn hidden_message_ids_includes_head_message_ids() {
    let mut s = CompactionState::default();
    let mut c = cc("u1", "a1", false);
    c.head_message_ids = vec!["h1".to_string(), "h2".to_string(), "u1".to_string()];
    s.push_completed(c);
    let h = s.hidden_message_ids();
    assert!(h.contains("h1"));
    assert!(h.contains("h2"));
    assert!(h.contains("u1"));
    assert!(h.contains("a1"));
    assert_eq!(h.len(), 4);
}

#[test]
fn v1_completed_compaction_deserializes_to_empty_head_message_ids() {
    let json = r#"{
            "user_msg_id":"u1",
            "assistant_msg_id":"a1",
            "tail_start_id":null,
            "summary_text":"summary",
            "auto":false,
            "overflow":false
        }"#;
    let c: CompletedCompaction = serde_json::from_str(json).unwrap();
    assert!(c.head_message_ids.is_empty());
}

#[test]
fn summary_trigger_finds_the_summary_message() {
    let mut s = CompactionState::default();
    s.push_completed(cc("u1", "a1", false));
    s.push_completed(cc("u2", "a2", true));
    assert_eq!(s.summary_trigger("a1"), Some(CompactionTrigger::Manual));
    assert_eq!(s.summary_trigger("a2"), Some(CompactionTrigger::Auto));
    // The trigger message and unrelated messages are not summaries.
    assert_eq!(s.summary_trigger("u1"), None);
    assert_eq!(s.summary_trigger("other"), None);
}

#[test]
fn upsert_marker_merges() {
    let mut s = CompactionState::default();
    s.upsert_marker("m1", |m| m.is_summary = true);
    s.upsert_marker("m1", |m| m.synthetic_continue = true);
    let m = s.marker("m1").unwrap();
    assert!(m.is_summary);
    assert!(m.synthetic_continue);
    assert_eq!(s.marker_count(), 1);
}

#[test]
fn default_serializable_roundtrip() {
    let s = CompactionState::default();
    let j = serde_json::to_string(&s).unwrap();
    let back: CompactionState = serde_json::from_str(&j).unwrap();
    assert_eq!(back.version, CompactionState::VERSION);
    assert!(back.completed.is_empty());
}
