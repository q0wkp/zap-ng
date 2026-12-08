use warp_multi_agent_api as api;
use warp_multi_agent_api::message::tool_call::{RunShellCommand, Tool};
use warp_multi_agent_api::message::tool_call_result::Result as ToolResult;
use warp_multi_agent_api::message::{
    AgentOutput, Message as MessageKind, ToolCall, ToolCallResult, UserQuery,
};

use super::*;
use crate::ai::agent::conversation::AIConversationId;
use crate::ai::byop_compaction::state::CompletedCompaction;

fn timestamp(seconds: i64) -> prost_types::Timestamp {
    prost_types::Timestamp { seconds, nanos: 0 }
}

fn user_query(id: &str, request_id: &str, text: &str, seconds: i64) -> api::Message {
    api::Message {
        id: id.to_owned(),
        task_id: "root".to_owned(),
        request_id: request_id.to_owned(),
        timestamp: Some(timestamp(seconds)),
        message: Some(MessageKind::UserQuery(UserQuery {
            query: text.to_owned(),
            ..Default::default()
        })),
        ..Default::default()
    }
}

fn agent_output(id: &str, request_id: &str, text: &str, seconds: i64) -> api::Message {
    api::Message {
        id: id.to_owned(),
        task_id: "root".to_owned(),
        request_id: request_id.to_owned(),
        timestamp: Some(timestamp(seconds)),
        message: Some(MessageKind::AgentOutput(AgentOutput {
            text: text.to_owned(),
        })),
        ..Default::default()
    }
}

fn tool_call(id: &str, request_id: &str, call_id: &str, seconds: i64) -> api::Message {
    api::Message {
        id: id.to_owned(),
        task_id: "root".to_owned(),
        request_id: request_id.to_owned(),
        timestamp: Some(timestamp(seconds)),
        message: Some(MessageKind::ToolCall(ToolCall {
            tool_call_id: call_id.to_owned(),
            tool: Some(Tool::RunShellCommand(RunShellCommand {
                command: "ls".to_owned(),
                ..Default::default()
            })),
        })),
        ..Default::default()
    }
}

fn tool_result(
    id: &str,
    request_id: &str,
    call_id: &str,
    output: &str,
    seconds: i64,
) -> api::Message {
    #[allow(deprecated)]
    let result = api::RunShellCommandResult {
        command: "ls".to_owned(),
        output: output.to_owned(),
        exit_code: 0,
        result: Some(api::run_shell_command_result::Result::CommandFinished(
            api::ShellCommandFinished {
                output: output.to_owned(),
                exit_code: 0,
                command_id: call_id.to_owned(),
                start_ts: None,
                finish_ts: None,
            },
        )),
    };
    api::Message {
        id: id.to_owned(),
        task_id: "root".to_owned(),
        request_id: request_id.to_owned(),
        timestamp: Some(timestamp(seconds)),
        message: Some(MessageKind::ToolCallResult(ToolCallResult {
            tool_call_id: call_id.to_owned(),
            context: None,
            result: Some(ToolResult::RunShellCommand(result)),
        })),
        ..Default::default()
    }
}

fn conversation(messages: Vec<api::Message>) -> AIConversation {
    AIConversation::new_restored(
        AIConversationId::new(),
        vec![api::Task {
            id: "root".to_owned(),
            messages,
            ..Default::default()
        }],
        None,
    )
    .expect("a conversation")
}

fn record(seen: usize) -> HarnessSessionRecord {
    HarnessSessionRecord {
        conversation_id: AIConversationId::new(),
        harness: warp_cli::agent::Harness::Claude,
        session_id: "session".to_owned(),
        working_directory: std::path::PathBuf::from("/repo"),
        last_seen_exchange_count: seen,
    }
}

fn complete_compaction(conversation: &mut AIConversation) {
    conversation
        .compaction_state
        .push_completed(CompletedCompaction {
            user_msg_id: "u1".to_owned(),
            assistant_msg_id: "s1".to_owned(),
            head_message_ids: vec!["u1".to_owned(), "a1".to_owned()],
            tail_start_id: Some("u2".to_owned()),
            summary_text: Some("the earlier work in one paragraph".to_owned()),
            auto: false,
            overflow: false,
        });
}

fn compacted_conversation() -> AIConversation {
    let mut conversation = conversation(vec![
        user_query("u1", "r1", "first question", 1),
        agent_output("a1", "r1", "first answer", 2),
        user_query("u2", "r2", "second question", 3),
        agent_output("a2", "r2", "second answer", 4),
        agent_output("s1", "compact", "the earlier work in one paragraph", 5),
        user_query("u3", "r3", "third question", 6),
        agent_output("a3", "r3", "third answer", 7),
        user_query("u4", "r4", "fourth question", 8),
        agent_output("a4", "r4", "fourth answer", 9),
    ]);
    complete_compaction(&mut conversation);
    conversation
}

#[test]
fn a_new_agent_gets_each_turn_once_with_its_tool_calls_and_results() {
    let conversation = conversation(vec![
        user_query("u1", "r1", "run the listing", 1),
        tool_call("tc1", "r1", "call-1", 2),
        tool_result("tr1", "r1", "call-1", "README.md", 3),
        agent_output("a1", "r1", "it is there", 4),
        user_query("u2", "r2", "and again", 5),
        agent_output("a2", "r2", "done", 6),
    ]);

    let handed = conversation_handover(&conversation, None, 10_000).expect("a handover");
    assert_eq!(handed.included_turns, 2);
    assert_eq!(handed.text.matches("USER:\nrun the listing").count(), 1);
    assert!(handed.text.contains("USER:\nand again"));
    assert!(handed.text.contains("TOOL CALL run_shell_command [call-1]"));
    assert!(handed.text.contains("TOOL RESULT [call-1]"));
    assert!(handed.text.contains("README.md"));
    assert!(!handed.compacted);
}

#[test]
fn a_resumed_agent_gets_only_the_missed_turns() {
    let conversation = conversation(vec![
        user_query("u1", "r1", "seen first", 1),
        agent_output("a1", "r1", "first answer", 2),
        user_query("u2", "r2", "seen second", 3),
        agent_output("a2", "r2", "second answer", 4),
        user_query("u3", "r3", "missed third", 5),
        agent_output("a3", "r3", "third answer", 6),
    ]);

    let handed =
        conversation_handover(&conversation, Some(&record(2)), 10_000).expect("a handover");
    assert_eq!(handed.included_turns, 1);
    assert!(handed.text.contains("USER:\nmissed third"));
    assert!(!handed.text.contains("USER:\nseen first"));
    assert!(!handed.text.contains("USER:\nseen second"));
}

#[test]
fn a_compacted_conversation_hands_over_the_summary_then_each_later_turn_once() {
    let conversation = compacted_conversation();

    let handed = conversation_handover(&conversation, None, 10_000).expect("a handover");
    assert!(!handed.compacted);
    assert_eq!(handed.included_turns, 3);
    assert_eq!(
        handed
            .text
            .matches("the earlier work in one paragraph")
            .count(),
        1
    );
    assert_eq!(handed.text.matches("USER:\nsecond question").count(), 1);
    assert_eq!(handed.text.matches("USER:\nthird question").count(), 1);
    assert_eq!(handed.text.matches("USER:\nfourth question").count(), 1);
    assert!(!handed.text.contains("USER:\nfirst question"));
    assert!(handed.text.contains("<compacted-summary>"));
}

#[test]
fn a_resumed_agent_before_a_compaction_gets_the_summary_and_what_it_missed() {
    let conversation = compacted_conversation();

    // It saw the summarized head and the retained tail, but not the summary appended after
    // them; it gets the summary and the turns after it, not the tail again.
    let handed =
        conversation_handover(&conversation, Some(&record(2)), 10_000).expect("a handover");
    assert_eq!(handed.included_turns, 2);
    assert_eq!(
        handed
            .text
            .matches("the earlier work in one paragraph")
            .count(),
        1
    );
    assert!(handed.text.contains("USER:\nthird question"));
    assert!(!handed.text.contains("USER:\nfirst question"));
    assert!(!handed.text.contains("USER:\nsecond question"));
}

#[test]
fn a_resumed_agent_after_a_compaction_is_not_told_the_summary_again() {
    let conversation = compacted_conversation();

    // It already saw the summary exchange and the third turn; only the fourth is missed.
    let handed =
        conversation_handover(&conversation, Some(&record(4)), 10_000).expect("a handover");
    assert_eq!(handed.included_turns, 1);
    assert!(handed.text.contains("USER:\nfourth question"));
    assert!(!handed.text.contains("the earlier work in one paragraph"));
    assert!(!handed.text.contains("<compacted-summary>"));
}

#[test]
fn a_tool_result_is_capped_the_way_a_native_request_caps_it() {
    let long_output = "x".repeat(40_000);
    let conversation = conversation(vec![
        user_query("u1", "r1", "show everything", 1),
        tool_call("tc1", "r1", "call-1", 2),
        tool_result("tr1", "r1", "call-1", &long_output, 3),
        agent_output("a1", "r1", "that is long", 4),
    ]);

    let handed = conversation_handover(&conversation, None, 100_000).expect("a handover");
    assert!(handed.text.contains("TOOL RESULT [call-1]"));
    assert!(
        handed
            .text
            .contains("bytes of this tool result were left out"),
        "the result was not capped: {} bytes",
        handed.text.len()
    );
    assert!(handed.text.len() < long_output.len());
}

#[test]
fn a_tool_result_persisted_outside_the_exchange_is_handed_over() {
    // A finished tool result is persisted by the BYOP preflight with its own request id:
    // it is appended to the task source but never to an exchange's `added_message_ids`.
    // ZapNG's next request still sends it from the task source, so the handover must see it
    // too. Reproduce that storage shape by removing the result from the turn's exchange.
    let conversation = conversation(vec![
        user_query("u1", "r1", "read the file", 1),
        tool_call("tc1", "r1", "call-1", 2),
        tool_result("tr1", "r1", "call-1", "README.md", 3),
        agent_output("a1", "r1", "it is there", 4),
    ]);
    let messages = conversation.all_linearized_messages();
    let mut exchange = conversation.all_exchanges()[0].clone();
    exchange
        .added_message_ids
        .remove(&MessageId::new("tr1".to_owned()));
    let claimed_by_exchanges = exchange.added_message_ids.clone();

    let text = exchange_tool_transcript(&messages, &exchange, &claimed_by_exchanges);
    assert!(
        text.contains("TOOL CALL run_shell_command [call-1]"),
        "{text}"
    );
    assert!(text.contains("TOOL RESULT [call-1]"), "{text}");
    assert!(text.contains("README.md"), "{text}");
}

#[test]
fn a_turn_over_the_budget_drops_the_oldest_with_the_exact_notice() {
    crate::i18n::init(Some("en"));
    let conversation = conversation(vec![
        user_query("u1", "r1", &"x".repeat(2_000), 1),
        agent_output("a1", "r1", "old answer", 2),
        user_query("u2", "r2", "newest question", 3),
        agent_output("a2", "r2", "newest answer", 4),
    ]);

    let handed = conversation_handover(&conversation, None, 100).expect("a handover");
    assert!(handed.compacted);
    assert_eq!(handed.included_turns, 1);
    assert!(
        handed.text.starts_with(&format!(
            "{}\n\n",
            crate::t!("agent-harness-handover-compacted")
        )),
        "{}",
        handed.text
    );
    assert!(handed.text.contains("USER:\nnewest question"));
    assert!(!handed.text.contains("USER:\nxxx"));
}

#[test]
fn an_empty_conversation_has_no_handover() {
    let conversation = conversation(Vec::new());
    assert!(conversation_handover(&conversation, None, 10_000).is_none());
    assert!(build_handover(&[], None, 10_000).is_none());
}

#[test]
fn a_checkpoint_is_framed_as_the_request_builder_frames_it() {
    let handed = build_handover(
        &["USER:\nafter compaction\n\nAGENT:\nnewest answer".to_owned()],
        Some("older history in one paragraph"),
        10_000,
    )
    .expect("a handover");
    assert!(
        handed
            .text
            .contains(&crate::ai::byop_compaction::prompt::frame_checkpoint(
                "older history in one paragraph"
            )),
        "{}",
        handed.text
    );
}
