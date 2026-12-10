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
    use warp_multi_agent_api as api;

    use crate::ai::agent::task::helper::ToolCallExt;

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
#[path = "handover_tests.rs"]
mod tests;
