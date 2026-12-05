// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! What the session toolbar and the profile tree show of a zmx session besides its name:
//! one small element for each detail (the clients attached, when it was created, its
//! working directory, the program in its foreground), each with its own icon and a tooltip
//! that says what it is.

use pathfinder_geometry::vector::vec2f;
use warp_core::ui::appearance::Appearance;
use warpui::elements::{
    ChildAnchor, CrossAxisAlignment, Element, Flex, Hoverable, MouseStateHandle, OffsetPositioning,
    ParentAnchor, ParentElement, ParentOffsetBounds, Stack, Text, Wrap,
};
use warpui::text_layout::ClipConfig;
use warpui::ui_components::components::UiComponent;

use super::widgets;
use crate::terminal::zmx::{self, Age, SessionInfo};
use crate::ui_components::icons::Icon;

/// What a detail tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailKind {
    Clients,
    Created,
    Directory,
    Foreground,
    /// The command the session was created to run, where the foreground program is not
    /// known.
    Command,
    /// zmx could not reach the session.
    Unreachable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub kind: DetailKind,
    pub text: String,
    /// What the tooltip says, where it says more than what the detail is.
    pub note: Option<String>,
}

/// How long ago, in words.
pub fn age_text(age: Age) -> String {
    match age {
        Age::JustNow => crate::t!("ssh-profiles-zmx-age-now"),
        Age::Minutes(count) => crate::t!("ssh-profiles-zmx-age-minutes", count = count),
        Age::Hours(count) => crate::t!("ssh-profiles-zmx-age-hours", count = count),
        Age::Days(count) => crate::t!("ssh-profiles-zmx-age-days", count = count),
    }
}

/// The details of `session` worth showing, in the order they are shown. `now` is the time
/// in seconds since the Unix epoch, and `home` the home directory paths are shortened by.
pub fn details(session: &SessionInfo, now: i64, home: Option<&str>) -> Vec<Detail> {
    let mut details = Vec::new();
    if let Some(error) = &session.error {
        details.push(Detail {
            kind: DetailKind::Unreachable,
            text: crate::t!("ssh-profiles-zmx-unreachable"),
            note: Some(crate::t!(
                "ssh-profiles-zmx-unreachable-tooltip",
                error = error.clone()
            )),
        });
        return details;
    }
    if let Some(count) = session.clients {
        details.push(Detail {
            kind: DetailKind::Clients,
            text: crate::t!("ssh-profiles-zmx-clients", count = count),
            note: None,
        });
    }
    if let Some(program) = &session.foreground {
        details.push(Detail {
            kind: DetailKind::Foreground,
            text: program.clone(),
            note: None,
        });
    } else if let Some(command) = &session.command {
        details.push(Detail {
            kind: DetailKind::Command,
            text: command.clone(),
            note: None,
        });
    }
    if let Some(cwd) = &session.cwd {
        details.push(Detail {
            kind: DetailKind::Directory,
            text: zmx::short_path(cwd, home),
            note: None,
        });
    }
    if let Some(created) = session.created.filter(|created| *created > 0) {
        details.push(Detail {
            kind: DetailKind::Created,
            text: age_text(zmx::age(created, now)),
            note: None,
        });
    }
    details
}

fn icon(kind: DetailKind) -> Icon {
    match kind {
        DetailKind::Clients => Icon::Users,
        DetailKind::Created => Icon::Clock,
        DetailKind::Directory => Icon::Folder,
        DetailKind::Foreground => Icon::Terminal,
        DetailKind::Command => Icon::Play,
        DetailKind::Unreachable => Icon::AlertTriangle,
    }
}

/// What the tooltip of a detail says it is.
pub fn tooltip(kind: DetailKind) -> String {
    match kind {
        DetailKind::Clients => crate::t!("ssh-profiles-zmx-clients-tooltip"),
        DetailKind::Created => crate::t!("ssh-profiles-zmx-created-tooltip"),
        DetailKind::Directory => crate::t!("ssh-profiles-zmx-directory-tooltip"),
        DetailKind::Foreground => crate::t!("ssh-profiles-zmx-foreground-tooltip"),
        DetailKind::Command => crate::t!("ssh-profiles-zmx-command-tooltip"),
        // Its tooltip is the error, which the detail carries.
        DetailKind::Unreachable => String::new(),
    }
}

/// The time now, in seconds since the Unix epoch.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}

/// One detail: its icon and its text, with the tooltip saying what it is under the pointer.
/// It takes the width of its text, so it can stand in a row beside elements that shrink.
pub fn render_detail(
    detail: Detail,
    mouse: MouseStateHandle,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = if detail.kind == DetailKind::Unreachable {
        theme.ui_error_color()
    } else {
        theme.sub_text_color(theme.surface_2()).into()
    };
    let content = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(4.)
        .with_child(widgets::icon(icon(detail.kind), color.into(), 12.))
        .with_child(
            Text::new_inline(
                detail.text,
                appearance.ui_font_family(),
                appearance.ui_font_footnote(),
            )
            .with_color(color)
            .with_clip(ClipConfig::ellipsis())
            .finish(),
        )
        .finish();
    let tip = detail.note.unwrap_or_else(|| tooltip(detail.kind));
    let tool_tip = appearance.ui_builder().tool_tip(tip).build().finish();
    let mut content = Some(content);
    let mut tool_tip = Some(tool_tip);
    Hoverable::new(mouse, move |state| {
        let mut stack = Stack::new();
        if let Some(content) = content.take() {
            stack.add_child(content);
        }
        if state.is_hovered() {
            if let Some(tool_tip) = tool_tip.take() {
                stack.add_positioned_overlay_child(
                    tool_tip,
                    OffsetPositioning::offset_from_parent(
                        vec2f(0., -4.),
                        ParentOffsetBounds::WindowByPosition,
                        ParentAnchor::TopLeft,
                        ChildAnchor::BottomLeft,
                    ),
                );
            }
        }
        stack.finish()
    })
    .finish()
}

/// The details of a session in a row that wraps where it is too narrow, for a column that
/// gives it its width. `mouse` gives the hover state of each detail by its kind.
pub fn render_details(
    details: Vec<Detail>,
    mouse: impl Fn(DetailKind) -> MouseStateHandle,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let mut row = Wrap::row().with_spacing(12.).with_run_spacing(4.);
    for detail in details {
        let state = mouse(detail.kind);
        row.add_child(render_detail(detail, state, appearance));
    }
    row.finish()
}

#[cfg(test)]
#[path = "zmx_view_tests.rs"]
mod tests;
