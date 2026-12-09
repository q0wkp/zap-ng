//! The conversation text handed to an agent that is taking over a conversation.
//!
//! ZapNG's own agent sees a projection of the conversation: completed compactions replace their
//! head with a checkpoint, and the projection is append-only. The handover uses the same
//! projection so a new agent starts from what the conversation actually means, not from a
//! separate summary. See [`super::AgentHarnessModel::handover_for`] for the selection of whole
//! conversation vs. missed turns.

use std::collections::HashSet;

use crate::ai::agent::conversation::AIConversation;
use crate::ai::agent::{AIAgentExchange, MessageId};
use crate::ai::agent_providers::{chat_stream, tool_result_budget, tools};
use crate::ai::byop_compaction;
use crate::persistence::HarnessSessionRecord;

/// The text handed over, and whether it was reduced to fit the agent's budget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoverContext {
    /// The transcript, framed as a checkpoint when it starts with a compaction summary.
    pub text: String,
    /// Whether older turns were dropped to fit the budget.
    pub compacted: bool,
    /// How many conversation turns made it into `text`.
    pub included_turns: usize,
}

/// Builds the handover text from already-formatted turns. `summary` is the completed compaction
/// checkpoint, when the agent has not already seen it.
pub fn build_handover(
    turns: &[String],
    summary: Option<&str>,
    token_limit: usize,
) -> Option<HandoverContext> {
    let rendered = |start: usize, trimmed: bool| {
        let mut text = String::new();
        if let Some(summary) = summary {
            text.push_str(&byop_compaction::prompt::frame_checkpoint(summary));
            text.push_str("\n\n");
        }
        if start > 0 || trimmed {
            text.push_str(&crate::t!("agent-harness-handover-compacted"));
            text.push_str("\n\n");
        }
        for turn in &turns[start..] {
            if !turn.trim().is_empty() {
                text.push_str(turn.trim_end());
                text.push_str("\n\n");
            }
        }
        text
    };

    if turns.is_empty() && summary.is_none() {
        return None;
    }

    let limit = token_limit.max(1);
    let mut start = 0;
    let mut text = rendered(start, false);
    while start + 1 < turns.len() && byop_compaction::token::estimate(&text) > limit {
        start += 1;
        text = rendered(start, false);
    }

    let mut compacted = start > 0;
    if byop_compaction::token::estimate(&text) > limit {
        // Even the newest turn alone is over the budget. Keep its head and tail rather than
        // handing over a prompt the agent certainly cannot take.
        let without_summary = summary.is_none();
        text = if without_summary {
            byop_compaction::algorithm::trim_text(&text)
        } else {
            let summary_text =
                byop_compaction::prompt::frame_checkpoint(summary.unwrap_or_default());
            format!(
                "{summary_text}\n\n{}",
                byop_compaction::algorithm::trim_text(&turns.last().cloned().unwrap_or_default())
            )
        };
        compacted = true;
    }

    Some(HandoverContext {
        text,
        compacted,
        included_turns: turns.len().saturating_sub(start),
    })
}

/// Projects `conversation` into the turns a harness taking over should see.
pub(super) fn conversation_handover(
    conversation: &AIConversation,
    record: Option<&HarnessSessionRecord>,
    token_limit: usize,
) -> Option<HandoverContext> {
    let exchanges = conversation.all_exchanges();
    let seen = record
        .map(|record| record.last_seen_exchange_count)
        .unwrap_or(0)
        .min(exchanges.len());

    // The request builder replaces a completed compaction's head with its checkpoint: every
    // message in `hidden_message_ids` is skipped and the summary is inserted where the first
    // of them was. The first message that is not hidden after that checkpoint is where the
    // retained history starts, so a handover must start at its exchange.
    let retained_from = first_retained_exchange(conversation, &exchanges).unwrap_or(0);
    let from = seen.max(retained_from).min(exchanges.len());
    // A run that already saw the checkpoint need not be told it again; a new run, or one that
    // stopped before the compaction, gets it. The summary message's exchange says when the
    // checkpoint was appended.
    let summary = latest_summary_exchange(conversation, &exchanges)
        .filter(|summary_exchange| *summary_exchange >= seen)
        .and_then(|_| {
            conversation
                .compaction_state
                .completed()
                .iter()
                .rev()
                .find_map(|compaction| compaction.summary_text.clone())
        });

    let messages = conversation.all_linearized_messages();
    let hidden = conversation.compaction_state.hidden_message_ids();
    // Messages a request builder persisted outside any exchange (the BYOP preflight appends a
    // finished tool result straight to the task source) are still part of the transcript. They
    // are claimed by the exchange that made the matching tool call, below.
    let claimed_by_exchanges: HashSet<MessageId> = exchanges
        .iter()
        .flat_map(|exchange| exchange.added_message_ids.iter().cloned())
        .collect();
    let turns: Vec<String> = exchanges[from..]
        .iter()
        // The compaction's own exchange (its trigger and summary messages) is hidden from
        // ZapNG's own agent; only the summary checkpoint above represents it.
        .filter(|exchange| {
            exchange.added_message_ids.is_empty()
                || exchange
                    .added_message_ids
                    .iter()
                    .any(|id| !hidden.contains(&**id))
        })
        .filter_map(|exchange| {
            let mut text = exchange.format_for_copy(None);
            let tools = exchange_tool_transcript(&messages, exchange, &claimed_by_exchanges);
            if !tools.is_empty() {
                if !text.trim().is_empty() {
                    text.push_str("\n\n");
                }
                text.push_str(&tools);
            }
            (!text.trim().is_empty()).then_some(text)
        })
        .collect();

    build_handover(&turns, summary.as_deref(), token_limit)
}

/// The exchange where the retained history after the latest completed compaction starts.
///
/// The request builder skips every message in
/// [`crate::ai::byop_compaction::state::CompactionState::hidden_message_ids`] and inserts the
/// summary at the compaction's anchor, the first summarized message. The first message after
/// that anchor that is not hidden is therefore the first message ZapNG's own agent still sees
/// verbatim. `None` when no compaction hid anything; `Some(exchanges.len())` when the
/// compaction covered everything and only the summary remains.
fn first_retained_exchange(
    conversation: &AIConversation,
    exchanges: &[&AIAgentExchange],
) -> Option<usize> {
    let latest = conversation.compaction_state.completed().last()?;
    let hidden: HashSet<String> = conversation.compaction_state.hidden_message_ids();
    if hidden.is_empty() {
        return None;
    }
    let messages = conversation.all_linearized_messages();
    let anchor = messages
        .iter()
        .position(|message| message.id == latest.user_msg_id)?;
    let Some(first_visible_id) = messages
        .iter()
        .skip(anchor + 1)
        .find(|message| !hidden.contains(&message.id))
        .map(|message| message.id.as_str())
    else {
        return Some(exchanges.len());
    };
    Some(
        exchanges
            .iter()
            .position(|exchange| {
                exchange
                    .added_message_ids
                    .iter()
                    .any(|id| &**id == first_visible_id)
            })
            .unwrap_or(exchanges.len()),
    )
}

/// The exchange of the latest completed compaction's summary message, when it is in the
/// conversation. It tells a resumed run whether the checkpoint was appended after it stopped.
fn latest_summary_exchange(
    conversation: &AIConversation,
    exchanges: &[&AIAgentExchange],
) -> Option<usize> {
    let summary_id = conversation
        .compaction_state
        .completed()
        .iter()
        .rev()
        .find_map(|compaction| {
            compaction
                .summary_text
                .as_ref()
                .map(|_| &compaction.assistant_msg_id)
        })?;
    exchanges.iter().position(|exchange| {
        exchange
            .added_message_ids
            .contains(&MessageId::new(summary_id.clone()))
    })
}

/// Renders the tool calls and results of `exchange`, in request order.
///
/// `format_for_copy` has no action model here, so it leaves tool calls and their results out.
/// The agent taking over still needs to know what was run and what it showed. Results go
/// through the same cap a request to ZapNG's own agent uses.
///
/// A result the request builder persisted straight into the task source is not among any
/// exchange's `added_message_ids` (the BYOP preflight does this for a finished action result),
/// but the next request still sends it and the task source still holds it. Such a result is
/// claimed by the exchange that made its tool call, which is where the request builder's
/// order puts it.
fn exchange_tool_transcript(
    messages: &[&warp_multi_agent_api::Message],
    exchange: &AIAgentExchange,
    claimed_by_exchanges: &HashSet<MessageId>,
) -> String {
    use crate::ai::agent::task::helper::ToolCallExt;
    use warp_multi_agent_api as api;

    let own_tool_calls: HashSet<&str> = messages
        .iter()
        .filter(|message| {
            exchange
                .added_message_ids
                .contains(&MessageId::new(message.id.clone()))
        })
        .filter_map(|message| match message.message.as_ref() {
            Some(api::message::Message::ToolCall(tool_call)) if tool_call.subagent().is_none() => {
                Some(tool_call.tool_call_id.as_str())
            }
            _ => None,
        })
        .collect();

    let mut parts = Vec::new();
    for message in messages {
        let message_id = MessageId::new(message.id.clone());
        let belongs_to_exchange = exchange.added_message_ids.contains(&message_id)
            || match message.message.as_ref() {
                Some(api::message::Message::ToolCallResult(result)) => {
                    !claimed_by_exchanges.contains(&message_id)
                        && own_tool_calls.contains(result.tool_call_id.as_str())
                }
                _ => false,
            };
        if !belongs_to_exchange {
            continue;
        }
        match message.message.as_ref() {
            Some(api::message::Message::ToolCall(tool_call)) => {
                // Virtual subagent calls are not calls the model made and are not replayed to
                // ZapNG's own agent either.
                if tool_call.subagent().is_some() {
                    continue;
                }
                let (name, arguments) = chat_stream::serialize_outgoing_tool_call(
                    tool_call,
                    None,
                    &message.server_message_data,
                );
                let arguments = serde_json::to_string_pretty(&arguments)
                    .unwrap_or_else(|_| arguments.to_string());
                parts.push(format!(
                    "TOOL CALL {name} [{}]:\n{arguments}",
                    tool_call.tool_call_id
                ));
            }
            Some(api::message::Message::ToolCallResult(result)) => {
                let content = if result.result.is_some() {
                    tools::serialize_result(result)
                } else if !message.server_message_data.is_empty() {
                    message.server_message_data.clone()
                } else {
                    r#"{"status":"empty"}"#.to_owned()
                };
                parts.push(format!(
                    "TOOL RESULT [{}]:\n{}",
                    result.tool_call_id,
                    tool_result_budget::cap(content)
                ));
            }
            _ => {}
        }
    }
    parts.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::agent::conversation::AIConversationId;
    use crate::ai::byop_compaction::state::CompletedCompaction;
    use warp_multi_agent_api as api;
    use warp_multi_agent_api::message::tool_call::{RunShellCommand, Tool};
    use warp_multi_agent_api::message::tool_call_result::Result as ToolResult;
    use warp_multi_agent_api::message::{
        AgentOutput, Message as MessageKind, ToolCall, ToolCallResult, UserQuery,
    };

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
}
