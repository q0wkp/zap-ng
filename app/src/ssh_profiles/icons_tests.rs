// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::HashSet;

use super::*;

#[test]
fn every_name_is_used_once() {
    let names: HashSet<&str> = PROFILE_ICONS.iter().map(|(name, _)| *name).collect();
    assert_eq!(names.len(), PROFILE_ICONS.len());
}

#[test]
fn an_unknown_or_empty_name_gets_the_default() {
    assert_eq!(profile_icon(""), Icon::Server01);
    assert_eq!(profile_icon("fas fa-desktop"), Icon::Server01);
    assert_eq!(group_icon(""), Icon::Folder);
    assert_eq!(profile_icon("globe"), Icon::Globe);
    assert_eq!(group_icon("globe"), Icon::Globe);
}

#[test]
fn the_picker_filters_by_name() {
    let found: Vec<&str> = matching_icons(" UB ")
        .iter()
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(found, ["github", "ubuntu"]);
    assert_eq!(matching_icons("").len(), PROFILE_ICONS.len());
}

#[test]
fn a_stored_colour_tints_and_anything_else_falls_back() {
    let fallback = Fill::Solid(ColorU::new(1, 2, 3, 255));
    assert_eq!(
        stored_color("#5cb85c"),
        Some(ColorU::new(0x5c, 0xb8, 0x5c, 255))
    );
    assert_eq!(
        stored_color(" #fd0 "),
        Some(ColorU::new(0xff, 0xdd, 0, 255))
    );
    assert_eq!(stored_color(""), None);
    assert_eq!(stored_color("green"), None);
    assert_eq!(
        tint("#0275d8", fallback),
        Fill::Solid(ColorU::new(0x02, 0x75, 0xd8, 255))
    );
    assert_eq!(tint("", fallback), fallback);
    assert_eq!(tint("#12", fallback), fallback);
}
