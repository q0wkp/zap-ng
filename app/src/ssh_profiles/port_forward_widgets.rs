// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! What the port forwarding panel and a forward's block in a terminal both show of one of
//! the program's forwards: the dot and the words that say where it stands, the error that
//! stopped it, the buttons that start, stop, restart and remove it, and what its ssh printed.

use warp_core::ui::appearance::Appearance;
use warp_core::ui::icons::Icon;
use warp_core::ui::theme::color::internal_colors;
use warpui::EntityId;
use warpui::color::ColorU;
use warpui::elements::{
    ClippedScrollStateHandle, ClippedScrollable, ConstrainedBox, Container, CornerRadius,
    CrossAxisAlignment, Element, Fill as ElementFill, Flex, MouseStateHandle, ParentElement,
    Radius, Rect, ScrollbarWidth, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;
use warpui::ui_components::components::UiComponent;
use warpui::units::IntoPixels;
use zap_ng_ssh_manager::profiles::{ForwardStatus, ForwardType};

use super::port_forwards::Entry;
use crate::ui_components::buttons::icon_button;

/// What the panel and the blocks of the program's forwards do.
#[derive(Clone, Debug, PartialEq)]
pub enum PortForwardAction {
    Start(String),
    Stop(String),
    Restart(String),
    Remove(String),
    /// Shows or hides the details of the forward.
    ToggleDetails(String),
    /// Makes the forward `index` of the terminal's connection one of the program's.
    KeepTerminalForward {
        terminal: EntityId,
        index: usize,
    },
    RemoveTerminalForward {
        terminal: EntityId,
        index: usize,
    },
    FocusTerminal(EntityId),
    ToggleNewForward,
    /// Takes the profile of that id as the new forward's host.
    PickProfile(String),
    SetKind(ForwardType),
    Create,
}

/// The size of the dot that says where a forward stands.
const DOT_SIZE: f32 = 8.;
/// The most the log takes before it scrolls.
const LOG_MAX_HEIGHT: f32 = 220.;
/// The lines of the log shown: the last ones.
const LOG_SHOWN: usize = 300;
const BUTTON_SIZE: f32 = 24.;

/// Keeps the log of `scroll` at its newest line, unless the pointer is on it: someone
/// reading an older line keeps it in view.
pub fn follow_log(scroll: &ClippedScrollStateHandle) {
    if !scroll.hovered() {
        // Past the end: the layout brings it back to the last line.
        scroll.scroll_to(1.0e9_f32.into_pixels());
    }
}

pub fn status_color(status: &ForwardStatus, appearance: &Appearance) -> ColorU {
    let theme = appearance.theme();
    match status {
        ForwardStatus::Up => theme.ui_green_color(),
        ForwardStatus::Connecting | ForwardStatus::Reconnecting { .. } => theme.ui_yellow_color(),
        ForwardStatus::Failed { .. } => theme.ui_error_color(),
        ForwardStatus::Stopped => theme.sub_text_color(theme.background()).into(),
    }
}

/// Where the forward stands, in a few words; for a failed one, ssh's error.
pub fn status_label(status: &ForwardStatus) -> String {
    match status {
        ForwardStatus::Stopped => crate::t!("port-forwards-status-stopped"),
        ForwardStatus::Connecting => crate::t!("port-forwards-status-connecting"),
        ForwardStatus::Up => crate::t!("port-forwards-status-up"),
        ForwardStatus::Reconnecting { attempt, delay } => crate::t!(
            "port-forwards-status-reconnecting",
            attempt = attempt.to_string(),
            seconds = delay.as_secs().max(1).to_string()
        ),
        // What ssh said is the status itself: "Address already in use" says more than
        // "Failed", next to the red cross.
        ForwardStatus::Failed { error } => error.clone(),
    }
}

pub fn dot(color: ColorU) -> Box<dyn Element> {
    ConstrainedBox::new(
        Rect::new()
            .with_background_color(color)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(DOT_SIZE / 2.)))
            .finish(),
    )
    .with_width(DOT_SIZE)
    .with_height(DOT_SIZE)
    .finish()
}

pub fn text(appearance: &Appearance, text: String, color: ColorU) -> Box<dyn Element> {
    Text::new_inline(text, appearance.ui_font_family(), appearance.ui_font_size())
        .with_color(color)
        .finish()
}

/// Text that wraps onto further lines where it is wider than its place.
pub fn wrapping(appearance: &Appearance, text: String, color: ColorU) -> Box<dyn Element> {
    Text::new(text, appearance.ui_font_family(), appearance.ui_font_size())
        .with_color(color)
        .finish()
}

pub fn bold(appearance: &Appearance, text: String, color: ColorU) -> Box<dyn Element> {
    Text::new_inline(text, appearance.ui_font_family(), appearance.ui_font_size())
        .with_color(color)
        .with_style(Properties::default().weight(Weight::Bold))
        .finish()
}

pub fn small(appearance: &Appearance, text: String, color: ColorU) -> Box<dyn Element> {
    Text::new(
        text,
        appearance.ui_font_family(),
        appearance.ui_font_footnote(),
    )
    .with_color(color)
    .finish()
}

pub fn main_color(appearance: &Appearance) -> ColorU {
    let theme = appearance.theme();
    theme.main_text_color(theme.background()).into()
}

pub fn sub_color(appearance: &Appearance) -> ColorU {
    let theme = appearance.theme();
    theme.sub_text_color(theme.background()).into()
}

/// A small button with an icon and a tooltip.
pub fn icon_action(
    appearance: &Appearance,
    mouse: MouseStateHandle,
    icon: Icon,
    tooltip: String,
    action: PortForwardAction,
) -> Box<dyn Element> {
    let tooltip = appearance.ui_builder().tool_tip(tooltip).build().finish();
    ConstrainedBox::new(
        icon_button(appearance, icon, false, mouse)
            .with_tooltip(move || tooltip)
            .build()
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
            .with_cursor(Cursor::PointingHand)
            .finish(),
    )
    .with_width(BUTTON_SIZE)
    .with_height(BUTTON_SIZE)
    .finish()
}

/// The buttons that act on the forward: start or stop, restart, remove.
pub fn controls(
    appearance: &Appearance,
    entry: &Entry,
    mouse: &dyn Fn(&str) -> MouseStateHandle,
) -> Box<dyn Element> {
    let id = entry.id().to_string();
    let mut row = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(2.);
    if entry.status.is_active() {
        row.add_child(icon_action(
            appearance,
            mouse("stop"),
            Icon::Stop,
            crate::t!("port-forwards-stop"),
            PortForwardAction::Stop(id.clone()),
        ));
    } else {
        row.add_child(icon_action(
            appearance,
            mouse("start"),
            Icon::Play,
            crate::t!("port-forwards-start"),
            PortForwardAction::Start(id.clone()),
        ));
    }
    row.add_child(icon_action(
        appearance,
        mouse("restart"),
        Icon::RefreshCcw,
        crate::t!("port-forwards-restart"),
        PortForwardAction::Restart(id.clone()),
    ));
    row.add_child(icon_action(
        appearance,
        mouse("remove"),
        Icon::Trash,
        crate::t!("port-forwards-remove"),
        PortForwardAction::Remove(id),
    ));
    row.finish()
}

/// What the forward's details show: the last lines its ssh printed. The error that stopped
/// it is its status, shown above them.
pub fn details(
    appearance: &Appearance,
    entry: &Entry,
    scroll: ClippedScrollStateHandle,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut column = Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(6.);
    column.add_child(small(
        appearance,
        crate::t!("port-forwards-log"),
        sub_color(appearance),
    ));
    let skip = entry.log.len().saturating_sub(LOG_SHOWN);
    let log: Vec<&str> = entry.log.iter().skip(skip).map(String::as_str).collect();
    let log = if log.is_empty() {
        crate::t!("port-forwards-log-empty")
    } else {
        log.join("\n")
    };
    let log = Text::new(
        log,
        appearance.monospace_font_family(),
        appearance.ui_font_footnote(),
    )
    .with_color(main_color(appearance))
    .finish();
    let log = ClippedScrollable::vertical(
        scroll,
        Container::new(log).with_uniform_padding(8.).finish(),
        ScrollbarWidth::Custom(4.),
        theme.nonactive_ui_detail().into(),
        theme.active_ui_detail().into(),
        ElementFill::None,
    )
    .with_overlayed_scrollbar()
    .finish();
    column.add_child(
        ConstrainedBox::new(
            Container::new(log)
                .with_background(internal_colors::fg_overlay_1(theme))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                .finish(),
        )
        .with_max_height(LOG_MAX_HEIGHT)
        .finish(),
    );
    column.finish()
}
