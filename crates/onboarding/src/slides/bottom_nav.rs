// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use warp_core::ui::appearance::Appearance;
use warpui_core::elements::{
    Align, Container, CrossAxisAlignment, Empty, Flex, MainAxisSize, ParentElement, Shrinkable,
};
use warpui_core::Element;

use crate::slides::progress_dots;

pub fn onboarding_bottom_nav(
    appearance: &Appearance,
    step_index: usize,
    step_count: usize,
    back_button: Option<Box<dyn Element>>,
    next_button: Option<Box<dyn Element>>,
) -> Box<dyn Element> {
    let dots = progress_dots::progress_dots(step_count, step_index, appearance);

    let back_button = back_button.unwrap_or_else(|| Empty::new().finish());
    let next_button = next_button.unwrap_or_else(|| Empty::new().finish());

    // Use equal-size flex slots on the left and right so the dots remain centered regardless of the
    // button widths.
    let left = Shrinkable::new(1., Align::new(back_button).left().finish()).finish();
    let right = Shrinkable::new(1., Align::new(next_button).right().finish()).finish();

    Container::new(
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(left)
            .with_child(dots)
            .with_child(right)
            .finish(),
    )
    .finish()
}
