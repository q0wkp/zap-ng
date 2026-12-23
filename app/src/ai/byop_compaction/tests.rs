// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: followed dsh's pressure, retention, trimming and
// checkpoint rules instead of opencode's tail turns.

//! Unit tests for the dsh-shaped compaction: pressure arithmetic, retention, trimming,
//! instruction text, checkpoint framing, summary commit and runtime-context snapshots.

use ai_types::AIConversationId;
use warp_multi_agent_api as api;

use super::algorithm::{MessageRef, Role, ToolOutputRef, select, trim_decisions, trim_text, turns};
use super::commit::{SummarySource, commit_summarization};
use super::config::CompactionConfig;
use super::consts::*;
use super::overflow::{
    CompactionDecision, ModelLimit, auto_compaction_threshold, decide, needs_auto_compaction,
    retain_tokens, should_recover_overflow,
};
use super::prompt::{CHECKPOINT_PREAMBLE, COMPACTION_INSTRUCTION, build_prompt, frame_checkpoint};
use super::state::{CompactionState, CompletedCompaction, RuntimeContextSnapshot};
use super::token::estimate;
use crate::ai::agent::conversation::AIConversation;

// -- token ---------------------------------------------------------------

#[test]
fn token_estimate_empty() {
    assert_eq!(estimate(""), 0);
}

#[test]
fn token_estimate_short() {
    // "hello world" = 11 chars → round(11/4) = 3
    assert_eq!(estimate("hello world"), 3);
}

// -- pressure arithmetic --------------------------------------------------

fn model() -> ModelLimit {
    ModelLimit {
        context: 128_000,
        max_output: 8_000,
    }
}

#[test]
fn trigger_is_the_smaller_of_the_ratio_and_the_headroom_bound() {
    let cfg = CompactionConfig::default();
    // min(128_000 * 0.8, 128_000 - 8_000 - 65_536) = min(102_400, 54_464)
    assert_eq!(auto_compaction_threshold(&cfg, model()), 54_464);

    // A smaller headroom lets the ratio win.
    let cfg = CompactionConfig {
        headroom_tokens: 4_096,
        ..Default::default()
    };
    assert_eq!(auto_compaction_threshold(&cfg, model()), 102_400);
}

#[test]
fn retain_is_a_share_of_the_input_budget() {
    let cfg = CompactionConfig::default();
    assert_eq!(retain_tokens(&cfg, model()), 19_200); // (128_000 - 8_000) * 0.16
    let cfg = CompactionConfig {
        retain_ratio: 0.25,
        ..Default::default()
    };
    assert_eq!(retain_tokens(&cfg, model()), 30_000);
}

#[test]
fn auto_compaction_starts_at_the_trigger() {
    let cfg = CompactionConfig::default();
    let trigger = auto_compaction_threshold(&cfg, model());
    assert!(needs_auto_compaction(&cfg, trigger, model()));
    assert!(!needs_auto_compaction(&cfg, trigger - 1, model()));
    assert!(!needs_auto_compaction(&cfg, 0, model()));
    let off = CompactionConfig {
        auto: false,
        ..Default::default()
    };
    assert!(!needs_auto_compaction(&off, 1_000_000, model()));
}

#[test]
fn a_headroom_that_exhausts_the_window_triggers_at_zero() {
    let cfg = CompactionConfig {
        headroom_tokens: 200_000,
        ..Default::default()
    };
    assert_eq!(auto_compaction_threshold(&cfg, model()), 0);
}

#[test]
fn trimming_that_relieves_pressure_skips_the_summary() {
    let cfg = CompactionConfig::default();
    let trigger = auto_compaction_threshold(&cfg, model());
    assert_eq!(
        decide(&cfg, model(), trigger - 1, None),
        CompactionDecision::None
    );
    assert_eq!(
        decide(&cfg, model(), trigger + 1, None),
        CompactionDecision::Summarize
    );
    assert_eq!(
        decide(&cfg, model(), trigger + 1, Some(trigger - 1)),
        CompactionDecision::TrimRelieved
    );
    assert_eq!(
        decide(&cfg, model(), trigger + 1, Some(trigger + 1)),
        CompactionDecision::Summarize
    );
}

#[test]
fn a_confirmed_overflow_recovers_once() {
    let cfg = CompactionConfig::default();
    assert!(should_recover_overflow(&cfg, false));
    assert!(!should_recover_overflow(&cfg, true));
    let off = CompactionConfig {
        auto: false,
        ..Default::default()
    };
    assert!(!should_recover_overflow(&off, false));
}

#[test]
fn config_rejects_a_retain_ratio_not_below_the_threshold() {
    let cfg = CompactionConfig {
        threshold_ratio: 0.5,
        retain_ratio: 0.5,
        ..Default::default()
    };
    assert!(!cfg.is_valid());
    assert!(CompactionConfig::default().is_valid());
}

// -- algorithm: turns / select / trim ------------------------------------

#[derive(Debug, Clone)]
struct M {
    id: u32,
    role: Role,
    is_compaction: bool,
    is_summary: bool,
    size: usize,
    tools: Vec<ToolOutputRef<u32>>,
}

impl M {
    fn user(id: u32, size: usize) -> Self {
        Self {
            id,
            role: Role::User,
            is_compaction: false,
            is_summary: false,
            size,
            tools: vec![],
        }
    }
    fn user_compaction(id: u32) -> Self {
        Self {
            id,
            role: Role::User,
            is_compaction: true,
            is_summary: false,
            size: 0,
            tools: vec![],
        }
    }
    fn assistant(id: u32, size: usize) -> Self {
        Self {
            id,
            role: Role::Assistant,
            is_compaction: false,
            is_summary: false,
            size,
            tools: vec![],
        }
    }
    fn summary(id: u32) -> Self {
        Self {
            id,
            role: Role::Assistant,
            is_compaction: false,
            is_summary: true,
            size: 100,
            tools: vec![],
        }
    }
    fn assistant_with_tools(id: u32, tools: Vec<ToolOutputRef<u32>>) -> Self {
        Self {
            id,
            role: Role::Assistant,
            is_compaction: false,
            is_summary: false,
            size: 0,
            tools,
        }
    }
}

impl MessageRef for M {
    type Id = u32;
    type CallId = u32;
    fn id(&self) -> u32 {
        self.id
    }
    fn role(&self) -> Role {
        self.role
    }
    fn is_compaction_marker(&self) -> bool {
        self.is_compaction
    }
    fn is_summary(&self) -> bool {
        self.is_summary
    }
    fn estimate_size(&self) -> usize {
        self.size
    }
    fn tool_outputs(&self) -> Vec<ToolOutputRef<u32>> {
        self.tools.clone()
    }
}

fn sum_size(slice: &[M]) -> usize {
    slice.iter().map(|m| m.size).sum()
}

#[test]
fn turns_basic() {
    let msgs = vec![
        M::user(1, 10),
        M::assistant(2, 20),
        M::user(3, 10),
        M::assistant(4, 30),
        M::user(5, 10),
    ];
    let t = turns(&msgs);
    assert_eq!(t.len(), 3);
    assert_eq!((t[0].start, t[0].end), (0, 2));
    assert_eq!((t[1].start, t[1].end), (2, 4));
    assert_eq!((t[2].start, t[2].end), (4, 5));
}

#[test]
fn turns_skips_compaction_marker() {
    let msgs = vec![
        M::user(1, 10),
        M::assistant(2, 20),
        M::user_compaction(99),
        M::assistant(3, 30),
        M::user(4, 10),
    ];
    let t = turns(&msgs);
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].id, 1);
    assert_eq!(t[1].id, 4);
}

#[test]
fn select_keeps_the_newest_turns_that_fit_the_retain_budget() {
    // Five turns of 200 tokens; a 10% retain share of 8,000 is 800 tokens, so the newest
    // four turns (800) stay and the first is summarized.
    let msgs: Vec<M> = (0..5)
        .flat_map(|i| vec![M::user(i * 2 + 1, 100), M::assistant(i * 2 + 2, 100)])
        .collect();
    let cfg = CompactionConfig {
        retain_ratio: 0.1,
        ..Default::default()
    };
    let limit = ModelLimit {
        context: 10_000,
        max_output: 2_000,
    };
    let r = select(&msgs, &cfg, limit, sum_size);
    assert_eq!(r.head_end, 2);
    assert_eq!(r.tail_start_id, Some(3));
}

#[test]
fn select_splits_the_newest_turn_when_it_alone_is_too_large() {
    let msgs = vec![
        M::user(1, 100),
        M::user(2, 100),
        M::assistant(3, 100),
        M::assistant(4, 100),
        M::assistant(5, 100),
        M::assistant(6, 100),
    ];
    // (10,000 - 2,000) * 0.03125 = 250: the newest turn (500) does not fit whole, but its
    // last two messages (200) do.
    let cfg = CompactionConfig {
        retain_ratio: 0.03125,
        ..Default::default()
    };
    let limit = ModelLimit {
        context: 10_000,
        max_output: 2_000,
    };
    let r = select(&msgs, &cfg, limit, sum_size);
    assert_eq!(r.head_end, 4);
    assert_eq!(r.tail_start_id, Some(5));
}

#[test]
fn select_with_no_turns_summarizes_everything() {
    let msgs: Vec<M> = vec![];
    let r = select(&msgs, &CompactionConfig::default(), model(), sum_size);
    assert_eq!(r.head_end, 0);
    assert_eq!(r.tail_start_id, None);
}

// -- trimming ------------------------------------------------------------

fn tool_output(call_id: u32, size: usize) -> ToolOutputRef<u32> {
    ToolOutputRef {
        call_id,
        tool_name: "bash".to_string(),
        output_size: size,
        completed: true,
        already_compacted: false,
    }
}

#[test]
fn only_an_oversized_completed_tool_output_is_trimmed() {
    let msgs = vec![
        M::user(1, 10),
        M::assistant_with_tools(2, vec![tool_output(101, TRIM_THRESHOLD_CHARS)]),
        M::assistant_with_tools(3, vec![tool_output(102, TRIM_THRESHOLD_CHARS + 1)]),
    ];
    assert_eq!(trim_decisions(&msgs), vec![3]);
}

#[test]
fn an_already_trimmed_output_stops_the_scan() {
    let mut already = tool_output(101, TRIM_THRESHOLD_CHARS + 1);
    already.already_compacted = true;
    let msgs = vec![
        M::assistant_with_tools(1, vec![tool_output(100, TRIM_THRESHOLD_CHARS + 1)]),
        M::assistant_with_tools(2, vec![already]),
        M::assistant_with_tools(3, vec![tool_output(102, TRIM_THRESHOLD_CHARS + 1)]),
    ];
    assert_eq!(trim_decisions(&msgs), vec![3]);
}

#[test]
fn trimming_stops_at_a_summary_boundary() {
    let big = || tool_output(101, TRIM_THRESHOLD_CHARS + 1);
    let msgs = vec![
        M::assistant_with_tools(1, vec![big()]),
        M::summary(2),
        M::assistant_with_tools(3, vec![big()]),
    ];
    assert_eq!(trim_decisions(&msgs), vec![3]);
}

#[test]
fn trim_text_keeps_the_head_tail_and_marker() {
    let text: String = ('a'..='z').cycle().take(20_000).collect();
    let trimmed = trim_text(&text);
    let expected = format!(
        "{}{}{}",
        text.chars().take(TRIM_HEAD_CHARS).collect::<String>(),
        TRIM_MARKER,
        text.chars()
            .rev()
            .take(TRIM_TAIL_CHARS)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>()
    );
    assert_eq!(trimmed, expected);
    assert!(trimmed.chars().count() <= TRIM_THRESHOLD_CHARS);
    assert!(trimmed.contains("middle pruned"));
}

#[test]
fn trim_text_leaves_a_short_result_alone() {
    assert_eq!(trim_text("short"), "short");
    let boundary = "x".repeat(TRIM_THRESHOLD_CHARS);
    assert_eq!(trim_text(&boundary), boundary);
}

#[test]
fn trim_text_never_splits_a_unicode_scalar() {
    let text = "🦀".repeat(10_000);
    let trimmed = trim_text(&text);
    assert_eq!(
        trimmed.chars().filter(|c| *c == '🦀').count(),
        TRIM_HEAD_CHARS + TRIM_TAIL_CHARS
    );
}

// -- instruction and checkpoint framing ----------------------------------

#[test]
fn the_instruction_is_dshs_fixed_text() {
    for section in [
        "## Primary Request and Intent",
        "## Key Technical Concepts",
        "## Files and Code",
        "## Errors and Fixes",
        "## Pending Jobs",
        "## Current Work",
        "## Next Step",
        "## Critical Context",
        "<compacted-summary>",
    ] {
        assert!(
            COMPACTION_INSTRUCTION.contains(section),
            "missing {section}"
        );
    }
}

#[test]
fn a_compact_argument_is_appended_after_the_instruction() {
    let plain = build_prompt(None);
    assert_eq!(plain, COMPACTION_INSTRUCTION);
    assert_eq!(build_prompt(Some("  ")), COMPACTION_INSTRUCTION);
    let with = build_prompt(Some("keep the test names"));
    assert!(with.starts_with(COMPACTION_INSTRUCTION));
    assert!(with.ends_with("Additional instructions from the user:\nkeep the test names"));
}

#[test]
fn a_checkpoint_is_framed_with_the_preamble_and_tags() {
    let framed = frame_checkpoint("  the summary  ");
    assert!(framed.starts_with(CHECKPOINT_PREAMBLE));
    assert!(framed.contains("<compacted-summary>\nthe summary\n</compacted-summary>"));
}

// -- state: runtime context ----------------------------------------------

#[test]
fn an_unchanged_runtime_context_is_not_recorded_twice() {
    let mut state = CompactionState::default();
    assert!(state.record_runtime_context(None, "ctx-1".into()));
    assert!(!state.record_runtime_context(Some("m1".into()), "ctx-1".into()));
    assert!(state.record_runtime_context(Some("m2".into()), "ctx-2".into()));
    assert_eq!(state.runtime_context().len(), 2);
}

#[test]
fn the_host_memory_is_recorded_when_it_changes_and_once_when_it_ends() {
    let mut state = CompactionState::default();
    // A conversation that never met a host with a memory carries nothing.
    assert!(!state.record_host_memory(None, None, "ended"));
    assert!(state.host_memory().is_empty());

    assert!(state.record_host_memory(Some("m1".into()), Some("mem-1".into()), "ended"));
    assert!(!state.record_host_memory(Some("m2".into()), Some("mem-1".into()), "ended"));
    assert!(state.record_host_memory(Some("m3".into()), Some("mem-2".into()), "ended"));
    // Leaving the session is told once.
    assert!(state.record_host_memory(Some("m4".into()), None, "ended"));
    assert!(!state.record_host_memory(Some("m5".into()), None, "ended"));
    assert!(state.record_host_memory(Some("m6".into()), Some("mem-2".into()), "ended"));
    let texts: Vec<&str> = state
        .host_memory()
        .iter()
        .map(|snapshot| snapshot.text.as_str())
        .collect();
    assert_eq!(texts, ["mem-1", "mem-2", "ended", "mem-2"]);
    // The runtime context is recorded apart from it.
    assert!(state.runtime_context().is_empty());
}

#[test]
fn a_host_memory_a_compaction_shadows_is_recorded_again() {
    let mut state = CompactionState::default();
    state.record_host_memory(Some("m1".into()), Some("mem".into()), "ended");
    let hidden: std::collections::HashSet<String> = ["m1".to_string()].into();
    state.prune_runtime_context(&hidden);
    assert!(state.host_memory().is_empty());
    assert!(state.record_host_memory(Some("m9".into()), Some("mem".into()), "ended"));
}

#[test]
fn a_state_stored_without_host_memory_still_reads() {
    let mut value = serde_json::to_value(CompactionState::default()).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .remove("host_memory")
        .unwrap();
    let state: CompactionState = serde_json::from_value(value).unwrap();
    assert!(state.host_memory().is_empty());
}

#[test]
fn compaction_drops_the_snapshots_it_shadows() {
    let mut state = CompactionState::default();
    state.record_runtime_context(None, "baseline".into());
    state.record_runtime_context(Some("m1".into()), "ctx-1".into());
    state.record_runtime_context(Some("m3".into()), "ctx-2".into());
    state.push_completed(cc("u1", "a1", true));
    let mut hidden = state.hidden_message_ids();
    hidden.insert("m1".to_string());
    state.prune_runtime_context(&hidden);
    // The m1 snapshot is shadowed; the baseline stays before the checkpoint and the m3
    // snapshot stays in the retained tail.
    assert_eq!(
        state.runtime_context(),
        &[
            RuntimeContextSnapshot {
                after_message_id: None,
                text: "baseline".into(),
            },
            RuntimeContextSnapshot {
                after_message_id: Some("m3".into()),
                text: "ctx-2".into(),
            },
        ]
    );
}

// -- commit --------------------------------------------------------------

fn ts(seconds: i64) -> prost_types::Timestamp {
    prost_types::Timestamp { seconds, nanos: 0 }
}

fn user_query(id: &str, task_id: &str, request_id: &str, seconds: i64) -> api::Message {
    api::Message {
        fetched_memories: vec![],
        id: id.to_string(),
        task_id: task_id.to_string(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(api::message::Message::UserQuery(api::message::UserQuery {
            query: format!("query-{id}"),
            ..Default::default()
        })),
        request_id: request_id.to_string(),
        timestamp: Some(ts(seconds)),
    }
}

fn agent_output(id: &str, task_id: &str, request_id: &str, seconds: i64) -> api::Message {
    api::Message {
        fetched_memories: vec![],
        id: id.to_string(),
        task_id: task_id.to_string(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(api::message::Message::AgentOutput(
            api::message::AgentOutput {
                text: format!("output-{id}"),
            },
        )),
        request_id: request_id.to_string(),
        timestamp: Some(ts(seconds)),
    }
}

fn invoke_skill(id: &str, task_id: &str, request_id: &str, seconds: i64) -> api::Message {
    let skill = ai::skills::ParsedSkill {
        path: warp_util::local_or_remote_path::LocalOrRemotePath::Local(std::path::PathBuf::from(
            "/repo/.agents/skills/demo/SKILL.md",
        )),
        name: "demo".to_string(),
        description: "A demo skill.".to_string(),
        content: "Run the checks and report.".to_string(),
        line_range: None,
        provider: ai::skills::SkillProvider::Agents,
        scope: ai::skills::SkillScope::Project,
    };
    api::Message {
        fetched_memories: vec![],
        id: id.to_string(),
        task_id: task_id.to_string(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(api::message::Message::InvokeSkill(
            api::message::InvokeSkill {
                skill: Some(skill.into()),
                user_query: None,
            },
        )),
        request_id: request_id.to_string(),
        timestamp: Some(ts(seconds)),
    }
}

fn conversation_with_messages(messages: Vec<api::Message>) -> AIConversation {
    let task = api::Task {
        id: "root".to_string(),
        messages,
        dependencies: None,
        description: String::new(),
        summary: String::new(),
        server_data: String::new(),
    };
    AIConversation::new_restored(AIConversationId::new(), vec![task], None).unwrap()
}

fn source(head: &[&str], history: &[&str]) -> SummarySource {
    SummarySource {
        head_message_ids: head.iter().map(|id| id.to_string()).collect(),
        history_message_ids: history.iter().map(|id| id.to_string()).collect(),
        completed_compactions: 0,
    }
}

const HISTORY: [&str; 4] = ["u1", "a1", "u2", "a2"];

fn conversation_with_summary(summary_text: &str) -> AIConversation {
    let mut summary = agent_output("s1", "root", "r3", 5);
    if let Some(api::message::Message::AgentOutput(a)) = summary.message.as_mut() {
        a.text = summary_text.to_string();
    }
    conversation_with_messages(vec![
        user_query("u1", "root", "r1", 1),
        agent_output("a1", "root", "r1", 2),
        user_query("u2", "root", "r2", 3),
        agent_output("a2", "root", "r2", 4),
        summary,
    ])
}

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
fn commit_summarization_hides_what_the_request_summarized() {
    let mut conversation = conversation_with_summary("the summary");

    assert!(commit_summarization(
        &mut conversation,
        true,
        &source(&["u1", "a1"], &HISTORY)
    ));
    let completed = conversation.compaction_state.completed().last().unwrap();
    assert_eq!(completed.user_msg_id, "u1");
    assert_eq!(completed.assistant_msg_id, "s1");
    assert_eq!(completed.head_message_ids, ["u1", "a1"]);
    assert_eq!(completed.tail_start_id.as_deref(), Some("u2"));
    assert_eq!(completed.summary_text.as_deref(), Some("the summary"));
    assert!(completed.auto);
    let hidden = conversation.compaction_state.hidden_message_ids();
    assert!(!hidden.contains("u2"));
    assert!(!hidden.contains("a2"));
}

#[test]
fn commit_summarization_refuses_an_empty_summary() {
    let mut conversation = conversation_with_summary("  \n");
    assert!(!commit_summarization(
        &mut conversation,
        true,
        &source(&["u1", "a1"], &HISTORY)
    ));
    assert!(conversation.compaction_state.completed().is_empty());
}

#[test]
fn commit_summarization_refuses_a_history_that_changed_meanwhile() {
    let mut conversation = conversation_with_summary("the summary");
    assert!(!commit_summarization(
        &mut conversation,
        true,
        &source(&["u0", "u1"], &["u0", "u1", "a1", "u2", "a2"])
    ));
    assert!(conversation.compaction_state.completed().is_empty());
}

#[test]
fn commit_summarization_prunes_shadowed_runtime_snapshots() {
    let mut conversation = conversation_with_summary("the summary");
    conversation
        .compaction_state
        .record_runtime_context(None, "baseline".into());
    conversation
        .compaction_state
        .record_runtime_context(Some("u1".into()), "ctx".into());
    assert!(commit_summarization(
        &mut conversation,
        true,
        &source(&["u1", "a1"], &HISTORY)
    ));
    // The baseline stays before the checkpoint; the snapshot anchored inside the shadowed
    // span is gone.
    assert_eq!(
        conversation.compaction_state.runtime_context(),
        &[RuntimeContextSnapshot {
            after_message_id: None,
            text: "baseline".into(),
        }]
    );
}

// -- balanced cut --------------------------------------------------------

#[derive(Debug, Clone)]
struct Pair {
    id: u32,
    role: Role,
    calls: Vec<u32>,
    result: Option<u32>,
    size: usize,
}

impl MessageRef for Pair {
    type Id = u32;
    type CallId = u32;
    fn id(&self) -> u32 {
        self.id
    }
    fn role(&self) -> Role {
        self.role
    }
    fn is_compaction_marker(&self) -> bool {
        false
    }
    fn is_summary(&self) -> bool {
        false
    }
    fn estimate_size(&self) -> usize {
        self.size
    }
    fn tool_outputs(&self) -> Vec<ToolOutputRef<u32>> {
        Vec::new()
    }
    fn tool_call_ids(&self) -> Vec<u32> {
        self.calls.clone()
    }
    fn tool_result_call_id(&self) -> Option<u32> {
        self.result
    }
}

#[test]
fn a_summary_cut_never_splits_a_tool_call_from_its_result() {
    let msgs = vec![
        Pair {
            id: 1,
            role: Role::User,
            calls: vec![],
            result: None,
            size: 100,
        },
        Pair {
            id: 2,
            role: Role::Assistant,
            calls: vec![7],
            result: None,
            size: 100,
        },
        Pair {
            id: 3,
            role: Role::Tool,
            calls: vec![],
            result: Some(7),
            size: 100,
        },
        Pair {
            id: 4,
            role: Role::User,
            calls: vec![],
            result: None,
            size: 100,
        },
        Pair {
            id: 5,
            role: Role::Assistant,
            calls: vec![],
            result: None,
            size: 100,
        },
    ];
    // Budget 400 would cut at the tool result (message 3); balancing moves the cut back before
    // the call (message 2), so the whole pair stays in the retained tail.
    let cfg = CompactionConfig {
        retain_ratio: 0.05,
        ..Default::default()
    };
    let limit = ModelLimit {
        context: 10_000,
        max_output: 2_000,
    };
    assert_eq!(retain_tokens(&cfg, limit), 400);
    let r = select(&msgs, &cfg, limit, |slice| {
        slice.iter().map(|m| m.size).sum()
    });
    assert_eq!(r.head_end, 1);
    assert_eq!(r.tail_start_id, Some(2));
}

/// A run started with a skill invocation has no UserQuery: the summary has to be anchored on
/// the invocation, or it is keyed by an id no message has and never reaches later requests.
#[test]
fn commit_summarization_anchors_on_a_skill_invocation() {
    let mut summary = agent_output("a2", "root", "r2", 3);
    if let Some(api::message::Message::AgentOutput(a)) = summary.message.as_mut() {
        a.text = "the summary".to_string();
    }
    let mut conversation = conversation_with_messages(vec![
        invoke_skill("s1", "root", "r1", 1),
        agent_output("a1", "root", "r1", 2),
        summary,
    ]);

    assert!(commit_summarization(
        &mut conversation,
        false,
        &source(&["s1", "a1"], &["s1", "a1"])
    ));
    let completed = conversation.compaction_state.completed().last().unwrap();
    assert_eq!(completed.user_msg_id, "s1");
    assert_eq!(completed.assistant_msg_id, "a2");
    assert!(
        conversation
            .compaction_state
            .hidden_message_ids()
            .contains("s1")
    );
}

#[test]
fn skill_invocation_is_a_user_turn_for_compaction() {
    use super::message_view::{build_tool_name_lookup, project};
    use super::state::CompactionState;

    let skill = invoke_skill("s1", "root", "r1", 1);
    let output = agent_output("a1", "root", "r1", 2);
    let messages = [&skill, &output];
    let state = CompactionState::default();
    let tool_names = build_tool_name_lookup(messages.iter().copied());
    let views = project(&messages, &state, &tool_names);

    assert!(views[0].role() == Role::User);
    assert!(views[0].estimate_size() > 0);
    assert_eq!(turns(&views).len(), 1);
}
