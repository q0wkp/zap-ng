// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

//! Utilities for filtering which tasks and exchanges should be shown in the blocklist.

use crate::ai::agent::AIAgentExchange;
use crate::ai::agent::conversation::AIConversation;
use crate::ai::agent::task::Task;

/// Returns whether a task's exchanges should be shown in the blocklist.
pub(super) fn should_show_task_in_blocklist(task: &Task) -> bool {
    // All tasks are visible in the blocklist aside from CLI (long-running command),
    // Warp documentation search, and conversation search subtasks.
    !task.is_cli_subagent()
        && !task.is_warp_documentation_search_subagent()
        && !task.is_conversation_search_subagent()
}

/// Returns true if the conversation contains at least one exchange that would be shown in the
/// blocklist (per `exchanges_for_blocklist`).
pub(crate) fn conversation_would_render_in_blocklist(conversation: &AIConversation) -> bool {
    !exchanges_for_blocklist(conversation).is_empty()
}

/// Returns all exchanges from a conversation that should be displayed in the blocklist.
/// Filters by task type using `should_show_task_in_blocklist` and skips hidden exchanges.
pub(crate) fn exchanges_for_blocklist(conversation: &AIConversation) -> Vec<&AIAgentExchange> {
    conversation
        .all_exchanges_by_task()
        .into_iter()
        .filter_map(|(task_id, exchanges)| {
            conversation
                .get_task(&task_id)
                .filter(|task| should_show_task_in_blocklist(task))
                .map(|_| exchanges)
        })
        .flatten()
        .filter(|exchange| !conversation.is_exchange_hidden(exchange.id))
        .collect()
}

#[cfg(test)]
#[path = "blocklist_filter_tests.rs"]
mod tests;
