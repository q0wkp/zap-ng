// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

//! Shared display metadata for [`Harness`] variants.
//!
//! Any UI surface that shows a harness to the user — the harness selector
//! dropdown, the conversation details sidebar, etc. — should source its label,
//! icon, and brand color from here so the two surfaces cannot drift.

use pathfinder_color::ColorU;
use warp_cli::agent::Harness;
use warp_core::ui::icons::Icon;

use crate::ai::agent::conversation::AIAgentHarness;
use crate::ai::blocklist::CLAUDE_ORANGE;
use crate::terminal::cli_agent::{GEMINI_BLUE, OPENAI_COLOR};

/// User-visible display name for a [`Harness`].
pub fn display_name(harness: Harness) -> String {
    match harness {
        Harness::Oz => crate::t!("ai-harness-zapng-agent"),
        Harness::Claude => "Claude Code".to_string(),
        Harness::OpenCode => "OpenCode".to_string(),
        Harness::Gemini => "Gemini CLI".to_string(),
        Harness::Codex => "Codex".to_string(),
        Harness::Pi => "Pi".to_string(),
        Harness::Antigravity => "Antigravity".to_string(),
        Harness::Unknown => crate::t!("common-unknown"),
    }
}

/// Leading icon for a [`Harness`].
pub fn icon_for(harness: Harness) -> Icon {
    match harness {
        Harness::Oz => Icon::Warp,
        Harness::Claude => Icon::ClaudeLogo,
        Harness::OpenCode => Icon::OpenCodeLogo,
        Harness::Gemini => Icon::GeminiLogo,
        Harness::Codex => Icon::OpenAILogo,
        Harness::Pi => Icon::Terminal,
        Harness::Antigravity => Icon::AntigravityLogo,
        Harness::Unknown => Icon::HelpCircle,
    }
}

/// Brand tint for a [`Harness`]'s icon. `None` means "use the surface's
/// default foreground color".
pub fn brand_color(harness: Harness) -> Option<ColorU> {
    match harness {
        Harness::Oz => None,
        Harness::Claude => Some(CLAUDE_ORANGE),
        Harness::OpenCode => None,
        Harness::Gemini => Some(GEMINI_BLUE),
        Harness::Codex => Some(OPENAI_COLOR),
        Harness::Pi | Harness::Antigravity | Harness::Unknown => None,
    }
}

/// Map [`AIAgentHarness`] (from `ServerAIConversationMetadata`) to the
/// canonical [`Harness`].
impl From<AIAgentHarness> for Harness {
    fn from(harness: AIAgentHarness) -> Self {
        match harness {
            AIAgentHarness::Oz => Harness::Oz,
            AIAgentHarness::ClaudeCode => Harness::Claude,
            AIAgentHarness::Gemini => Harness::Gemini,
            AIAgentHarness::Pi => Harness::Pi,
            AIAgentHarness::Antigravity => Harness::Antigravity,
            AIAgentHarness::Codex => Harness::Codex,
            AIAgentHarness::Unknown => Harness::Unknown,
        }
    }
}

impl PartialEq<Harness> for AIAgentHarness {
    fn eq(&self, other: &Harness) -> bool {
        Harness::from(*self) == *other
    }
}
