// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG, and followed dsh's
// pressure policy (threshold ratio, retain ratio and headroom) instead of opencode's tail turns.

//! Compaction configuration — follows dsh-compaction-basic's pressure policy:
//!
//! ```text
//! trigger = floor(min(W * thresholdRatio, W - O - headroomTokens))
//! retain  = floor((W - O) * retainRatio)
//! ```
//!
//! `W` is the model's context window and `O` the output tokens reserved for a reply. `auto`
//! turns automatic pressure compaction on, and `prune` makes the optional tool-output trimmer
//! run once a trigger qualifies.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactionConfig {
    /// Automatic pressure compaction, and overflow recovery, are on. Default true.
    pub auto: bool,
    /// Trim oversized tool outputs once a compaction trigger qualifies. Default true.
    pub prune: bool,
    /// Window fraction used in `floor(min(W * threshold_ratio, W - O - headroom))`.
    pub threshold_ratio: f64,
    /// Recent conversation kept verbatim as a fraction of `W - O`.
    pub retain_ratio: f64,
    /// Additional pressure headroom beyond the routed output reservation.
    pub headroom_tokens: usize,
    /// Optional dedicated summarization route. A different route does not share the
    /// conversation's cached prefix.
    pub compaction_model: Option<CompactionModelRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompactionModelRef {
    pub provider_id: String,
    pub model_id: String,
}

impl Default for CompactionConfig {
    fn default() -> Self {
        Self {
            auto: true,
            prune: true,
            threshold_ratio: super::consts::DEFAULT_THRESHOLD_RATIO,
            retain_ratio: super::consts::DEFAULT_RETAIN_RATIO,
            headroom_tokens: super::consts::DEFAULT_HEADROOM_TOKENS,
            compaction_model: None,
        }
    }
}

impl CompactionConfig {
    /// Whether configuration values are usable together. dsh rejects a retention ratio at
    /// least as large as the threshold ratio, since retention would never fit below the
    /// pressure line.
    pub fn is_valid(&self) -> bool {
        self.threshold_ratio.is_finite()
            && self.retain_ratio.is_finite()
            && self.threshold_ratio > 0.0
            && self.threshold_ratio <= 1.0
            && self.retain_ratio >= 0.0
            && self.retain_ratio < self.threshold_ratio
    }

    /// From `AISettings`, the settings ZapNG keeps in `zap-ng.toml`.
    pub fn from_settings(app: &warpui::AppContext) -> Self {
        use warpui::SingletonEntity as _;

        use crate::settings::AISettings;
        let s = AISettings::as_ref(app);
        let provider_id = s.byop_compaction_model_provider_id.to_string();
        let model_id = s.byop_compaction_model_id.to_string();
        let compaction_model = if !provider_id.is_empty() && !model_id.is_empty() {
            Some(CompactionModelRef {
                provider_id,
                model_id,
            })
        } else {
            None
        };
        let config = Self {
            auto: *s.byop_compaction_auto,
            prune: *s.byop_compaction_prune,
            threshold_ratio: *s.byop_compaction_threshold_ratio,
            retain_ratio: *s.byop_compaction_retain_ratio,
            headroom_tokens: *s.byop_compaction_headroom_tokens as usize,
            compaction_model,
        };
        if config.is_valid() {
            config
        } else {
            log::warn!(
                "[byop-compaction] invalid settings (threshold_ratio={}, retain_ratio={}); \
                 using the defaults",
                config.threshold_ratio,
                config.retain_ratio
            );
            Self {
                auto: config.auto,
                prune: config.prune,
                compaction_model: config.compaction_model,
                ..Self::default()
            }
        }
    }
}
