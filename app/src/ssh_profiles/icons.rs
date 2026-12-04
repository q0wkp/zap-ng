// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The icons a profile or a group can carry. The profiles file stores an icon by the name
//! given here, so the names stay as they are once released.

use pathfinder_color::ColorU;
use warp_core::ui::theme::Fill;
use zap_ng_ssh_manager::profiles::color_rgb;

use crate::ui_components::icons::Icon;

/// The icons offered, each with the name it is stored under, in the order the picker shows
/// them.
pub const PROFILE_ICONS: &[(&str, Icon)] = &[
    ("server", Icon::Server01),
    ("laptop", Icon::Laptop),
    ("terminal", Icon::Terminal),
    ("globe", Icon::Globe),
    ("cloud", Icon::Cloud),
    ("layers", Icon::LayersThree01),
    ("dataflow", Icon::Dataflow),
    ("folder", Icon::Folder),
    ("key", Icon::Key),
    ("lock", Icon::Lock),
    ("user", Icon::User),
    ("users", Icon::Users),
    ("code", Icon::Code1),
    ("bug", Icon::Bug),
    ("tool", Icon::Tool),
    ("gear", Icon::Gear),
    ("rocket", Icon::Rocket),
    ("lightning", Icon::Lightning),
    ("compass", Icon::Compass),
    ("bell", Icon::Bell),
    ("book", Icon::BookOpen),
    ("clock", Icon::Clock),
    ("pin", Icon::Pin),
    ("link", Icon::Link),
    ("image", Icon::Image),
    ("phone", Icon::Phone),
    ("git-branch", Icon::GitBranch),
    ("github", Icon::Github),
    ("docker", Icon::Docker),
    ("aws", Icon::Aws),
    ("linux", Icon::Linux),
    ("ubuntu", Icon::Ubuntu),
    ("debian", Icon::Debian),
    ("arch", Icon::Arch),
    ("kali", Icon::Kali),
];

/// The icon stored under `name`, if there is one.
pub fn icon_by_name(name: &str) -> Option<Icon> {
    PROFILE_ICONS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, icon)| *icon)
}

/// The icon of a profile: its own, or a server where it has none.
pub fn profile_icon(name: &str) -> Icon {
    icon_by_name(name).unwrap_or(Icon::Server01)
}

/// The icon of a group: its own, or a folder where it has none.
pub fn group_icon(name: &str) -> Icon {
    icon_by_name(name).unwrap_or(Icon::Folder)
}

/// A colour as the profiles store it (`#rrggbb` or `#rgb`); none when it is empty or
/// written another way.
pub fn stored_color(color: &str) -> Option<ColorU> {
    color_rgb(color).map(|[red, green, blue]| ColorU::new(red, green, blue, 255))
}

/// The colour an icon is drawn in: the profile's or the group's own, or `fallback` where
/// it has none.
pub fn tint(color: &str, fallback: Fill) -> Fill {
    stored_color(color).map(Fill::Solid).unwrap_or(fallback)
}

/// The names of the icons whose name contains `query`, in the picker's order.
pub fn matching_icons(query: &str) -> Vec<(&'static str, Icon)> {
    let query = query.trim().to_lowercase();
    PROFILE_ICONS
        .iter()
        .filter(|(name, _)| name.contains(&query))
        .copied()
        .collect()
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
