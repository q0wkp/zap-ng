// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: committed a summary only when it is complete and the history it summarized is unchanged, hiding the messages its request summarized and placing it where they began; renamed the Warp and Zap names to ZapNG.

//! 把刚刚完成的 SummarizeConversation 流的产出写回 conversation.compaction_state —
//! 对齐 opencode `compaction.ts processCompaction` 末尾的状态变更 + bus.publish(Compacted)。
//!
//! 本模块独立于 controller,作为可单元测试的 helper(虽然真实调用站点在 controller.rs)。

use warp_multi_agent_api as api;

use super::algorithm::trim_decisions;
use super::config::CompactionConfig;
use super::message_view::{build_tool_name_lookup, project};
use super::state::CompletedCompaction;
use crate::ai::agent::conversation::AIConversation;

/// A summary stream that ended without a usable summary: it was cut off, called a tool or wrote
/// nothing. Final, never retried, and its history is left as it was.
#[derive(Debug)]
pub struct IncompleteSummaryError {
    reason: &'static str,
}

impl std::error::Error for IncompleteSummaryError {}

impl std::fmt::Display for IncompleteSummaryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let reason = match self.reason {
            "it was cut off at the output limit" => {
                crate::t!("ai-byop-compaction-reason-output-limit")
            }
            "the model called a tool" => crate::t!("ai-byop-compaction-reason-tool-call"),
            "the provider filtered it" => crate::t!("ai-byop-compaction-reason-filtered"),
            "the model stopped before finishing" => {
                crate::t!("ai-byop-compaction-reason-stopped-early")
            }
            "it is empty" => crate::t!("ai-byop-compaction-reason-empty"),
            other => other.to_string(),
        };
        write!(
            f,
            "{}",
            crate::t!("ai-byop-compaction-summary-not-used", reason = reason)
        )
    }
}

impl IncompleteSummaryError {
    pub fn new(reason: &'static str) -> Self {
        Self { reason }
    }
}

/// What a summary request was built from: the ids of the messages it summarized and of every
/// message its history held, and how many compactions that history already carried.
#[derive(Debug, Clone, Default)]
pub struct SummarySource {
    pub head_message_ids: Vec<String>,
    pub history_message_ids: std::collections::HashSet<String>,
    pub completed_compactions: usize,
}

/// Writes the summary a summary stream just produced into `conversation.compaction_state`, as
/// opencode's `processCompaction` does at its end.
///
/// The summary is the last `AgentOutput` that was not in the request's history. It is committed
/// only when it is not empty, when the request summarized something, and when the history the
/// request was built from is still there unchanged (all its summarized messages present, no
/// other compaction committed meanwhile). It then hides exactly the messages the request
/// summarized, and takes the place of the first of them.
pub fn commit_summarization(
    conversation: &mut AIConversation,
    overflow: bool,
    source: &SummarySource,
) -> bool {
    if source.head_message_ids.is_empty() {
        log::warn!("[byop-compaction] commit: the summary request summarized nothing");
        return false;
    }
    if conversation.compaction_state.completed().len() != source.completed_compactions {
        log::warn!("[byop-compaction] commit: another compaction was committed meanwhile");
        return false;
    }
    let mut all_msgs: Vec<&api::Message> = conversation.all_linearized_messages();
    let current_ids: std::collections::HashSet<&str> =
        all_msgs.iter().map(|m| m.id.as_str()).collect();
    if let Some(missing) = source
        .head_message_ids
        .iter()
        .find(|id| !current_ids.contains(id.as_str()))
    {
        log::warn!(
            "[byop-compaction] commit: summarized message {missing} is gone from the history"
        );
        return false;
    }
    all_msgs.sort_by_key(|m| {
        m.timestamp
            .as_ref()
            .map(|ts| (ts.seconds, ts.nanos))
            .unwrap_or((0, 0))
    });
    let summary = all_msgs
        .iter()
        .rev()
        .find_map(|m| match m.message.as_ref()? {
            api::message::Message::AgentOutput(a)
                if !source.history_message_ids.contains(&m.id) =>
            {
                Some((m.id.clone(), a.text.clone()))
            }
            _ => None,
        });
    let Some((assistant_id, summary_text)) = summary else {
        log::warn!("[byop-compaction] commit: no new AgentOutput found — nothing to commit");
        return false;
    };
    if summary_text.trim().is_empty() {
        log::warn!("[byop-compaction] commit: the summary is empty");
        return false;
    }

    let head_message_ids = source.head_message_ids.clone();
    let anchor_id = head_message_ids[0].clone();
    let head: std::collections::HashSet<&str> =
        head_message_ids.iter().map(String::as_str).collect();
    let tail_start_id = all_msgs
        .iter()
        .find(|m| source.history_message_ids.contains(&m.id) && !head.contains(m.id.as_str()))
        .map(|m| m.id.clone());
    let summary_len = summary_text.len();
    let completed = CompletedCompaction {
        user_msg_id: anchor_id.clone(),
        assistant_msg_id: assistant_id.clone(),
        head_message_ids,
        tail_start_id,
        summary_text: Some(summary_text),
        auto: overflow,
        overflow,
    };
    log::info!(
        "[byop-compaction] commit: assistant_msg={} anchor_msg={} summary_len={} overflow={} head_count={} tail_start={:?}",
        assistant_id,
        anchor_id,
        summary_len,
        overflow,
        completed.head_message_ids.len(),
        completed.tail_start_id,
    );
    conversation.compaction_state.push_completed(completed);
    let hidden = conversation.compaction_state.hidden_message_ids();
    conversation.compaction_state.prune_runtime_context(&hidden);
    true
}

/// Trim oversized tool outputs — the only history rewrite a compaction may do before it
/// summarizes. Called once a compaction trigger qualifies, never before every request.
///
/// Computes which tool results are over [`super::consts::TRIM_THRESHOLD_CHARS`] and writes
/// `compaction_state.markers.tool_output_compacted_at`; the actual head/marker/tail replacement
/// happens in `chat_stream::build_chat_request` when it projects the request.
///
/// `cfg.prune == false` 时 no-op。
pub fn prune_now(conversation: &mut AIConversation, cfg: &CompactionConfig) -> usize {
    if !cfg.prune {
        return 0;
    }
    let all_msgs: Vec<&api::Message> = conversation.all_linearized_messages();
    if all_msgs.is_empty() {
        return 0;
    }
    let tool_names = build_tool_name_lookup(all_msgs.iter().copied());
    let state_snapshot = conversation.compaction_state.clone();
    let views = project(&all_msgs, &state_snapshot, &tool_names);
    // 用 trait 引用避免泛型推导歧义
    let views_ref: &[_] = &views;
    let decisions = trim_decisions::<super::message_view::ZapNGMessageView<'_>>(views_ref);
    if decisions.is_empty() {
        return 0;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut count = 0;
    for msg_id in decisions {
        if conversation
            .compaction_state
            .marker(&msg_id)
            .and_then(|m| m.tool_output_compacted_at)
            .is_none()
        {
            // msg_id 是 ToolCallResult 的 message id;mark_tool_compacted 会在 marker 上写时间戳
            conversation
                .compaction_state
                .mark_tool_compacted(msg_id, now_ms);
            count += 1;
        }
    }
    if count > 0 {
        log::info!("[byop-compaction] trimmed {count} oversized tool output(s)");
    }
    count
}
