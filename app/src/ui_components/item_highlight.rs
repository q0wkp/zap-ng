// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use pathfinder_color::ColorU;
use zap_ng_core::ui::theme::color::internal_colors;
use zap_ng_core::ui::theme::Fill;
use zap_ng_ui::elements::{CornerRadius, MouseState, Radius};
use zap_ng_ui::Element;

use crate::appearance::Appearance;
use crate::ui_components::blended_colors;
use crate::ui_components::icons::Icon;

/// Shared item highlight state for left-panel style lists (file tree, global search results,
/// zap-ng drive rows, etc.).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum ItemHighlightState {
    None,
    Selected,
    Hovered,
}

impl ItemHighlightState {
    pub fn new(is_selected: bool, mouse_state: &MouseState) -> Self {
        if is_selected {
            ItemHighlightState::Selected
        } else if mouse_state.is_hovered() {
            ItemHighlightState::Hovered
        } else {
            ItemHighlightState::None
        }
    }

    pub fn text_and_icon_color(&self, appearance: &Appearance) -> ColorU {
        match self {
            ItemHighlightState::None => {
                blended_colors::text_sub(appearance.theme(), appearance.theme().background())
            }
            ItemHighlightState::Selected => appearance.theme().foreground().into(),
            ItemHighlightState::Hovered => {
                blended_colors::text_main(appearance.theme(), appearance.theme().background())
            }
        }
    }

    pub fn background_color(&self, appearance: &Appearance) -> Option<Fill> {
        match self {
            ItemHighlightState::None => None,
            ItemHighlightState::Selected => Some(internal_colors::fg_overlay_4(appearance.theme())),
            ItemHighlightState::Hovered => Some(internal_colors::fg_overlay_2(appearance.theme())),
        }
    }

    pub fn corner_radius(&self) -> Option<CornerRadius> {
        match self {
            ItemHighlightState::None => None,
            ItemHighlightState::Selected | ItemHighlightState::Hovered => {
                Some(CornerRadius::with_all(Radius::Pixels(4.)))
            }
        }
    }
}

pub(crate) enum ImageOrIcon {
    Icon(Icon),
    Image(Box<dyn Element>),
}
