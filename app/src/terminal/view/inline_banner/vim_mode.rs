// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use warp_core::ui::appearance::Appearance;
use warpui::Element;
use warpui::elements::MouseStateHandle;

use super::{
    InlineBannerButtonState, InlineBannerCloseButton, InlineBannerContent, InlineBannerStyle,
    InlineBannerTextButton, InlineBannerTextButtonVariant, render_inline_block_list_banner,
};
use crate::terminal::view::TerminalAction;

pub struct VimModeBannerState {
    pub id: usize,
    pub yes_button_mouse_state: MouseStateHandle,
    pub no_button_mouse_state: MouseStateHandle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VimModeBannerAction {
    Enable,
    Dismiss,
}

pub fn render_vim_mode_banner(
    state: &VimModeBannerState,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let active_ui_text_color = appearance.theme().active_ui_text_color();

    let buttons = vec![InlineBannerTextButton {
        text: crate::t!("terminal-enable"),
        text_color: active_ui_text_color.into_solid(),
        button_state: InlineBannerButtonState {
            on_click_event: TerminalAction::VimModeBanner(VimModeBannerAction::Enable),
            mouse_state_handle: state.yes_button_mouse_state.clone(),
        },
        font: Default::default(),
        position_id: None,
        variant: InlineBannerTextButtonVariant::Primary,
    }];

    let close_button = InlineBannerCloseButton(InlineBannerButtonState {
        on_click_event: TerminalAction::VimModeBanner(VimModeBannerAction::Dismiss),
        mouse_state_handle: state.no_button_mouse_state.clone(),
    });

    render_inline_block_list_banner(
        InlineBannerStyle::LowPriority,
        appearance,
        InlineBannerContent {
            title: crate::t!("terminal-vim-mode-title"),
            buttons,
            close_button: Some(close_button),
            ..Default::default()
        },
    )
}
