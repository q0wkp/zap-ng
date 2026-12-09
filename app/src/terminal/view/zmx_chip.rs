// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The chip that says a terminal is attached to a zmx session. It stands last in the row of
//! controls at the bottom of the terminal, whichever row that is (the input's buttons, a CLI
//! agent's footer, the footer of a long-running command), and opens the zmx menu.

use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warpui::Element;
use warpui::elements::{Hoverable, MouseStateHandle, ParentElement, Stack};
use warpui::platform::Cursor;
use warpui::ui_components::components::UiComponent;

use crate::context_chips::display_chip::{UdiChipConfig, render_udi_chip, udi_tooltip_positioning};
use crate::terminal::view::TerminalAction;

/// The chip for the zmx session `session`.
pub fn render(
    session: &str,
    mouse_state: MouseStateHandle,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let color = appearance.theme().ansi_fg_cyan();
    let session = session.to_owned();
    Hoverable::new(mouse_state, move |state| {
        let chip = render_udi_chip(
            UdiChipConfig::new_with_icon(Icon::LayersThree01, color, session.clone())
                .with_hovered(state.is_hovered()),
            appearance,
        );
        let mut stack = Stack::new().with_child(chip);
        if state.is_hovered() {
            let tool_tip = appearance
                .ui_builder()
                .tool_tip(crate::t!(
                    "terminal-zmx-chip-tooltip",
                    name = session.as_str()
                ))
                .build()
                .finish();
            stack.add_positioned_overlay_child(tool_tip, udi_tooltip_positioning());
        }
        stack.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(|ctx, _, position| {
        ctx.dispatch_typed_action(TerminalAction::OpenZmxMenu { position });
    })
    .finish()
}

/// The chip for the zmx session the terminal of `model` is attached to, if it is attached to one.
pub fn for_terminal(
    model: &crate::terminal::TerminalModel,
    mouse_state: &MouseStateHandle,
    appearance: &Appearance,
) -> Option<Box<dyn Element>> {
    let session = model.zmx_session()?;
    Some(render(session, mouse_state.clone(), appearance))
}
