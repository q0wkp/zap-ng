// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: declared the module that shows a compaction summary as a collapsed marker, and pointed to the auto-compaction check that is used.

//! BYOP 本地会话压缩 — 跟随 dsh-compaction-basic 的 prefix-cache 设计。
//!
//! 入口 API:
//! - [`overflow::needs_auto_compaction`] — 自动触发判断(基于 LLM response usage 或待发请求的估算大小)
//! - [`algorithm::select`] — 切分 head(送摘要 LLM) + tail(原样保留)
//! - [`commit::prune_now`] — 触发后裁剪过大的 tool output(不删消息)
//! - [`prompt::build_prompt`] — 拼摘要请求的最后一条 user 指令
//!
//! 与 warp 服务端 protobuf `SummarizeConversation` 解耦,只在 BYOP 路径生效。
pub mod algorithm;
pub mod commit;
pub mod config;
pub mod message_view;
pub mod overflow;
pub mod prompt;
pub mod state;
pub mod summary_marker;
pub mod token;

pub use config::CompactionConfig;

/// dsh-compaction-basic's defaults, and the tool-result pruner's:
/// 8,192 characters trimmed to the first 4,096 plus the last 1,024, joined by a marker.
pub mod consts {
    /// Window fraction at which automatic pressure compaction starts.
    pub const DEFAULT_THRESHOLD_RATIO: f64 = 0.8;
    /// Recent conversation kept verbatim as a fraction of `W - O`.
    pub const DEFAULT_RETAIN_RATIO: f64 = 0.16;
    /// Additional pressure headroom beyond the routed output reservation.
    pub const DEFAULT_HEADROOM_TOKENS: usize = 65_536;
    /// Trim a tool result whose text is longer than this many Unicode code points.
    pub const TRIM_THRESHOLD_CHARS: usize = 8_192;
    /// Leading code points kept when trimming.
    pub const TRIM_HEAD_CHARS: usize = 4_096;
    /// Trailing code points kept when trimming.
    pub const TRIM_TAIL_CHARS: usize = 1_024;
    /// The marker between the retained head and tail.
    pub const TRIM_MARKER: &str = "\n\n[... tool result middle pruned ...]\n\n";
    pub const CHARS_PER_TOKEN: usize = 4;
}

#[cfg(test)]
mod tests;
