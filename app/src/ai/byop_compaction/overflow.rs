// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: sized the limit from the model's own window and output
// limit, and followed dsh-compaction-basic's pressure arithmetic.

//! Overflow and pressure arithmetic — follows dsh-compaction-basic:
//!
//! ```text
//! trigger = floor(min(W * thresholdRatio, W - O - headroomTokens))
//! retain  = floor((W - O) * retainRatio)
//! ```
//!
//! `W` is the model's context window and `O` the output tokens reserved for a reply. A request
//! whose estimated or reported size reaches `trigger` is compacted; the newest `retain` tokens
//! stay verbatim.
use super::CompactionConfig;

/// 模型 token 限制 — 来源:models.dev metadata 或 BYOP provider 配置。
#[derive(Debug, Clone, Copy)]
pub struct ModelLimit {
    /// 整体 context window
    pub context: usize,
    /// 单次 response 最大 output token(请求为回复预留的 token)
    pub max_output: usize,
}

impl ModelLimit {
    /// 拿不到 metadata 时的保守回退(对齐当下 mainstream Anthropic/OpenAI 主力模型)。
    pub const FALLBACK: ModelLimit = ModelLimit {
        context: 200_000,
        max_output: 8_000,
    };

    /// The limit of a model whose context window and output limit are known (0 for unknown),
    /// narrowed to the profile's context-window limit when that is smaller. `None` when no
    /// window is known at all.
    ///
    /// The output reserved for a reply is capped as opencode's `maxOutputTokens` caps it, and
    /// at half the window, since some catalogs list a model's output limit as its whole window.
    pub fn for_model(
        context_window: usize,
        max_output: usize,
        profile_limit: Option<usize>,
    ) -> Option<ModelLimit> {
        let context = match (context_window, profile_limit.filter(|limit| *limit > 0)) {
            (0, None) => return None,
            (0, Some(limit)) => limit,
            (window, None) => window,
            (window, Some(limit)) => window.min(limit),
        };
        let max_output = if max_output == 0 {
            Self::FALLBACK.max_output
        } else {
            max_output
        };
        Some(ModelLimit {
            context,
            max_output: max_output.min(OUTPUT_TOKEN_MAX).min(context / 2),
        })
    }
}

/// The most output tokens reserved for a reply when sizing the input budget (opencode's
/// `OUTPUT_TOKEN_MAX`).
pub const OUTPUT_TOKEN_MAX: usize = 32_000;

/// The tokens available for conversation input: the window less the reply reservation.
pub fn usable(model: ModelLimit) -> usize {
    model.context.saturating_sub(model.max_output)
}

/// The token count at which automatic compaction starts:
/// `floor(min(W * threshold_ratio, W - O - headroom))`.
pub fn auto_compaction_threshold(cfg: &CompactionConfig, model: ModelLimit) -> usize {
    if model.context == 0 {
        return 0;
    }
    let by_ratio = (model.context as f64 * cfg.threshold_ratio).floor() as usize;
    let by_headroom = usable(model).saturating_sub(cfg.headroom_tokens);
    by_ratio.min(by_headroom)
}

/// The newest tokens kept verbatim when a compaction replaces the older history:
/// `floor((W - O) * retain_ratio)`.
pub fn retain_tokens(cfg: &CompactionConfig, model: ModelLimit) -> usize {
    if model.context == 0 {
        return 0;
    }
    (usable(model) as f64 * cfg.retain_ratio).floor() as usize
}

/// Whether a conversation of `tokens` tokens is to be compacted before it goes on. A count of 0
/// (a provider that reported no usage) never is.
pub fn needs_auto_compaction(cfg: &CompactionConfig, tokens: usize, model: ModelLimit) -> bool {
    cfg.auto && model.context > 0 && tokens > 0 && tokens >= auto_compaction_threshold(cfg, model)
}

/// Whether a provider-confirmed context-window overflow should be compacted and retried. One
/// retry per request; `auto: false` disables recovery, as in dsh-compaction-basic.
pub fn should_recover_overflow(cfg: &CompactionConfig, already_retried: bool) -> bool {
    cfg.auto && !already_retried
}

/// What a pressure-triggered compaction should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionDecision {
    /// Below the trigger: leave the conversation alone.
    None,
    /// A trigger qualified, trimming ran, and the trimmed request is below the trigger again:
    /// no summary is needed.
    TrimRelieved,
    /// Replace the oldest balanced span with a summary.
    Summarize,
}

/// Decide a pressure-triggered compaction. `tokens_after_trim` is `Some` only once the optional
/// tool-output trimmer has run, so trimming can relieve the pressure and skip the summary, as in
/// dsh-compaction-basic.
pub fn decide(
    cfg: &CompactionConfig,
    model: ModelLimit,
    tokens_before: usize,
    tokens_after_trim: Option<usize>,
) -> CompactionDecision {
    if !needs_auto_compaction(cfg, tokens_before, model) {
        return CompactionDecision::None;
    }
    if let Some(after) = tokens_after_trim
        && !needs_auto_compaction(cfg, after, model)
    {
        return CompactionDecision::TrimRelieved;
    }
    CompactionDecision::Summarize
}
