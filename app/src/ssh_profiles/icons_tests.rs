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
