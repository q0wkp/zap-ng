// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The marker the agent transcript shows in place of a compaction summary.
//!
//! The summary comes back from the model as an ordinary text message, so shown as it is it
//! reads like the agent's answer. The transcript shows a collapsed marker instead, which
//! expands to the summary. The message itself is unchanged: later requests read it from
//! history.

use super::state::{CompactionState, CompactionTrigger};

/// What the marker of a compaction summary says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryMarker {
    /// The summary is still streaming.
    Compacting,
    /// The compaction completed.
    Compacted(CompactionTrigger),
    /// The summary stopped (cancelled or failed) before the compaction completed.
    Stopped,
}

impl SummaryMarker {
    /// The marker for the output message `msg_id`, or `None` if it is not a compaction summary.
    ///
    /// A message is a summary if a completed compaction recorded it as one (this also holds for
    /// a restored conversation), or if it is the answer to a summarize request
    /// (`in_summarize_exchange`), which covers the summary until the compaction completes.
    /// `is_streaming` is whether that answer is still streaming.
    pub fn for_message(
        state: Option<&CompactionState>,
        msg_id: &str,
        in_summarize_exchange: bool,
        is_streaming: bool,
    ) -> Option<Self> {
        if let Some(trigger) = state.and_then(|state| state.summary_trigger(msg_id)) {
            Some(Self::Compacted(trigger))
        } else if !in_summarize_exchange {
            None
        } else if is_streaming {
            Some(Self::Compacting)
        } else {
            Some(Self::Stopped)
        }
    }

    pub fn header_text(self) -> String {
        match self {
            Self::Compacting => crate::t!("ai-block-compaction-summary-compacting"),
            Self::Compacted(CompactionTrigger::Auto) => {
                crate::t!("ai-block-compaction-summary-compacted-auto")
            }
            Self::Compacted(CompactionTrigger::Manual) => {
                crate::t!("ai-block-compaction-summary-compacted")
            }
            Self::Stopped => crate::t!("ai-block-compaction-summary-stopped"),
        }
    }
}

#[cfg(test)]
#[path = "summary_marker_tests.rs"]
mod summary_marker_tests;
