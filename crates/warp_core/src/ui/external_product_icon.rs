// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use warpui_core::elements::Icon as WarpUiIcon;

use crate::ui::theme::Fill;

#[derive(Clone, Copy)]
pub enum ExternalProductIcon {
    Heroku,
    Notion,
    Linear,
    Figma,
    Github,
    Slack,
    Composio,
    Resend,
    Sentry,
    YouDotCom,
}

impl ExternalProductIcon {
    const PREFIXES: &'static [(&'static str, Self)] = &[
        ("heroku", Self::Heroku),
        ("notion", Self::Notion),
        ("linear", Self::Linear),
        ("figma", Self::Figma),
        ("github", Self::Github),
        ("slack", Self::Slack),
        ("composio", Self::Composio),
        ("resend", Self::Resend),
        ("sentry", Self::Sentry),
        ("you.com", Self::YouDotCom),
    ];

    pub fn from_string(s: &str) -> Option<Self> {
        let s_lower = s.to_ascii_lowercase();
        Self::PREFIXES
            .iter()
            .find(|(prefix, _)| s_lower.starts_with(prefix))
            .map(|(_, icon)| *icon)
    }

    pub fn get_path(&self) -> &'static str {
        match self {
            Self::Heroku => "bundled/svg/heroku.svg",
            Self::Notion => "bundled/svg/notion.svg",
            Self::Linear => "bundled/svg/linear.svg",
            Self::Figma => "bundled/svg/figma.svg",
            Self::Github => "bundled/svg/github.svg",
            Self::Slack => "bundled/svg/slack-logo.svg",
            Self::Composio => "bundled/svg/composio.svg",
            Self::Resend => "bundled/svg/resend.svg",
            Self::Sentry => "bundled/svg/sentry.svg",
            Self::YouDotCom => "bundled/svg/you-com.svg",
        }
    }

    pub fn to_warpui_icon(&self, color: Fill) -> WarpUiIcon {
        let path = self.get_path();
        WarpUiIcon::new(path, color.into_solid())
    }
}
