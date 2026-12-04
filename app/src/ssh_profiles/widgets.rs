// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The pieces the lists of profiles share (the selector, the tree of the side panel, the
//! settings page), so that the same thing looks the same in each of them.

use pathfinder_color::ColorU;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::color::internal_colors;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::elements::{ConstrainedBox, Container, CornerRadius, Element, Radius, Text};
use warpui::text_layout::ClipConfig;
use warpui::ui_components::components::{Coords, UiComponentStyles};

use crate::ui_components::icons::Icon;

/// An icon in a square of `size`.
pub fn icon(icon: Icon, color: Fill, size: f32) -> Box<dyn Element> {
    ConstrainedBox::new(icon.to_warpui_icon(color).finish())
        .with_width(size)
        .with_height(size)
        .finish()
}

/// A small label in a box of its own: a group's count, where a profile comes from, a state.
pub fn badge(text: String, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    badge_box(
        Text::new_inline(
            text,
            appearance.ui_font_family(),
            appearance.ui_font_overline(),
        )
        .with_color(theme.sub_text_color(theme.background()).into())
        .finish(),
        theme,
    )
}

/// The box of a badge around `content`.
pub fn badge_box(content: Box<dyn Element>, theme: &WarpTheme) -> Box<dyn Element> {
    Container::new(content)
        .with_horizontal_padding(6.)
        .with_vertical_padding(2.)
        .with_background(internal_colors::fg_overlay_2(theme))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
        .finish()
}

/// The name of a profile or a group in a row. Where the row is too narrow for it, it ends
/// in an ellipsis.
pub fn name_text(text: String, color: ColorU, appearance: &Appearance) -> Text {
    Text::new_inline(
        text,
        appearance.ui_font_family(),
        appearance.ui_font_body_large(),
    )
    .with_color(color)
    .with_clip(ClipConfig::ellipsis())
}

/// The muted text beside a name.
pub fn description_text(text: String, color: ColorU, appearance: &Appearance) -> Text {
    Text::new_inline(text, appearance.ui_font_family(), appearance.ui_font_size())
        .with_color(color)
        .with_clip(ClipConfig::ellipsis())
}

/// The background of a row: marked while it is selected (or its menu is open), lighter
/// under the pointer, none otherwise.
pub fn row_background(theme: &WarpTheme, selected: bool, hovered: bool) -> Option<Fill> {
    if selected {
        Some(internal_colors::fg_overlay_3(theme))
    } else if hovered {
        Some(internal_colors::fg_overlay_1(theme))
    } else {
        None
    }
}

/// The frame of a text field; `focused` draws its border in the accent colour.
pub fn input_styles(theme: &WarpTheme, focused: bool) -> UiComponentStyles {
    let border: Fill = if focused {
        theme.accent()
    } else {
        internal_colors::neutral_3(theme).into()
    };
    UiComponentStyles {
        padding: Some(Coords {
            left: 10.,
            right: 10.,
            top: 6.,
            bottom: 6.,
        }),
        background: Some(theme.surface_2().into()),
        border_color: Some(border.into()),
        border_width: Some(1.),
        border_radius: Some(CornerRadius::with_all(Radius::Pixels(4.))),
        ..Default::default()
    }
}
