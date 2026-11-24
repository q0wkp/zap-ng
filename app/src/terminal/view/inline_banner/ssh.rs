// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use zap_ng_ui::elements::MouseStateHandle;
use zap_ng_ui::Element;

use super::{
    render_inline_block_list_banner, InlineBannerButtonState, InlineBannerContent,
    InlineBannerStyle, InlineBannerTextButton, InlineBannerTextButtonVariant,
};
use crate::appearance::Appearance;
use crate::terminal::view::TerminalAction;

#[derive(Clone, Copy, Debug)]
pub enum SSHBannerAction {
    LearnMore,
    Settings,
}

#[derive(Default)]
pub struct SSHBannerMouseStates {
    /// Hover state for the "Learn more" button in the SSH wrapper banner.
    pub learn_more: MouseStateHandle,
    /// Hover state for the "Settings" button in the SSH wrapper banner.
    pub settings: MouseStateHandle,
}

/// State necessary to render an SSH banner.
pub struct SSHBannerState {
    /// Whether this is a "wrapper enabled" or "wrapper disabled" version of the
    /// banner.
    pub wrapper_enabled: bool,
    pub mouse_states: SSHBannerMouseStates,
}

pub fn render_inline_ssh_wrapper_banner(
    state: &SSHBannerState,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let label_text_color = appearance.theme().active_ui_text_color().into_solid();

    let (style, title) = if state.wrapper_enabled {
        (
            InlineBannerStyle::LowPriority,
            "ZapNG SSH wrapper enabled".to_string(),
        )
    } else {
        (
            InlineBannerStyle::VeryLowPriority,
            "ZapNG SSH wrapper disabled".to_string(),
        )
    };
    let buttons = vec![
        InlineBannerTextButton {
            text: crate::t!("common-learn-more"),
            text_color: label_text_color,
            button_state: InlineBannerButtonState {
                on_click_event: TerminalAction::LegacySSHBanner(SSHBannerAction::LearnMore),
                mouse_state_handle: state.mouse_states.learn_more.clone(),
            },
            font: Default::default(),
            position_id: None,
            variant: InlineBannerTextButtonVariant::Secondary,
        },
        InlineBannerTextButton {
            text: crate::t!("common-settings"),
            text_color: label_text_color,
            button_state: InlineBannerButtonState {
                on_click_event: TerminalAction::LegacySSHBanner(SSHBannerAction::Settings),
                mouse_state_handle: state.mouse_states.settings.clone(),
            },
            font: Default::default(),
            position_id: None,
            variant: InlineBannerTextButtonVariant::Primary,
        },
    ];

    render_inline_block_list_banner(
        style,
        appearance,
        InlineBannerContent {
            title,
            buttons,
            ..Default::default()
        },
    )
}
