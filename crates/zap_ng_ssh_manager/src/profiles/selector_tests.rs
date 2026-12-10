// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::{ProfileGroup, template_profile};

fn stored(document: &mut ProfilesDocument, name: &str, group: &str, host: &str) -> Profile {
    let mut profile = Profile {
        name: name.into(),
        group: group.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    let id = document.write_profile(profile);
    document.profile(&id).unwrap().clone()
}

fn imported(alias: &str) -> Profile {
    Profile {
        id: format!("openssh-config:{alias}"),
        name: format!("{alias} (.ssh/config)"),
        group: "Imported from .ssh/config".into(),
        is_builtin: true,
        ..Default::default()
    }
}

fn label(option: &SelectorOption) -> String {
    match &option.action {
        SelectorAction::ClearRecent => "Clear recent profiles".into(),
        SelectorAction::OpenGroup { .. } => "Open all in group".into(),
        SelectorAction::ManageProfiles => "Manage profiles".into(),
        SelectorAction::QuickConnect => "Quick connect".into(),
        _ => String::new(),
    }
}

fn substring(text: &str, query: &str) -> Option<i64> {
    text.find(query).map(|at| -(at as i64))
}

fn names(options: &[SelectorOption]) -> Vec<String> {
    options
        .iter()
        .map(|option| {
            if option.name.is_empty() {
                label(option)
            } else {
                option.name.clone()
            }
        })
        .collect()
}

fn sample() -> (ProfilesDocument, Vec<Profile>, Vec<Profile>) {
    let mut document = ProfilesDocument::default();
    document.groups.push(ProfileGroup {
        id: "g".into(),
        name: "prod".into(),
        ..Default::default()
    });
    let web = stored(&mut document, "web", "g", "web.example.com");
    stored(&mut document, "db", "g", "db.example.com");
    stored(&mut document, "loose", "", "10.0.0.9");
    (
        document,
        vec![template_profile(), imported("alias")],
        vec![web],
    )
}

#[test]
fn with_nothing_typed_rows_go_by_weight_then_group_then_name() {
    let (document, builtins, recent) = sample();
    let shown = filter_options(
        &selector_options(&document, &builtins, &recent),
        "",
        label,
        substring,
    );
    assert_eq!(
        names(&shown),
        [
            "web",
            "Clear recent profiles",
            "loose",
            "db",
            "web",
            "Open all in group",
            "alias (.ssh/config)",
            "Manage profiles",
        ]
    );
    assert_eq!(shown[0].group, SelectorGroup::Recent);
    assert_eq!(shown[3].group, SelectorGroup::Path("prod".into()));
    // The row that opens the whole group closes it, wherever its name would sort.
    assert!(matches!(shown[5].action, SelectorAction::OpenGroup { .. }));
    assert_eq!(shown[6].group, SelectorGroup::BuiltIn);
}

#[test]
fn quick_connect_shows_only_once_something_is_typed_and_always_last() {
    let (document, builtins, recent) = sample();
    let options = selector_options(&document, &builtins, &recent);
    let shown = filter_options(&options, "  DB ", label, substring);
    assert_eq!(names(&shown), ["db", "Quick connect"]);
    let shown = filter_options(&options, "nothing-matches", label, substring);
    assert_eq!(names(&shown), ["Quick connect"]);
}

#[test]
fn typing_matches_the_group_and_the_host_too() {
    let (document, builtins, _) = sample();
    let options = selector_options(&document, &builtins, &[]);
    assert_eq!(
        names(&filter_options(&options, "10.0.0", label, substring)),
        ["loose", "Quick connect"]
    );
    let by_group = names(&filter_options(&options, "prod", label, substring));
    assert!(by_group.contains(&"web".to_string()) && by_group.contains(&"db".to_string()));
}

#[test]
fn the_template_and_hidden_profiles_are_not_listed() {
    let (mut document, builtins, _) = sample();
    let loose = document
        .profiles
        .iter()
        .find(|p| p.name == "loose")
        .unwrap()
        .id
        .clone();
    document.set_hidden(&loose, true);
    let shown = names(&selector_options(&document, &builtins, &[]));
    assert!(!shown.contains(&"loose".to_string()));
    assert!(!shown.contains(&"SSH connection".to_string()));
}

#[test]
fn built_in_profiles_can_be_left_out() {
    let (mut document, builtins, _) = sample();
    document.options.show_builtin_profiles = false;
    let shown = names(&selector_options(&document, &builtins, &[]));
    assert!(!shown.contains(&"alias (.ssh/config)".to_string()));
}

#[test]
fn recent_rows_follow_the_limit_and_the_stored_profile() {
    let (mut document, builtins, recent) = sample();
    let id = recent[0].id.clone();
    let mut renamed = document.profile(&id).unwrap().clone();
    renamed.name = "web2".into();
    document.write_profile(renamed);
    let options = selector_options(&document, &builtins, &recent);
    assert_eq!(options[0].name, "web2");
    assert_eq!(options[0].weight, -2);
    assert_eq!(options[1].action, SelectorAction::ClearRecent);

    document.options.show_recent_profiles = 0;
    let options = selector_options(&document, &builtins, &recent);
    assert!(
        options
            .iter()
            .all(|option| option.group != SelectorGroup::Recent)
    );
}

#[test]
fn a_recent_address_without_an_id_is_listed_as_it_was_kept() {
    let (document, builtins, _) = sample();
    let quick = crate::profiles::parse_quick_connect("me@host:2222").unwrap();
    let options = selector_options(&document, &builtins, std::slice::from_ref(&quick));
    assert_eq!(options[0].action, SelectorAction::Recent(quick));
    assert_eq!(
        options[0].free_input_equivalent.as_deref(),
        Some("me@host:2222")
    );
}

#[test]
fn a_group_offers_to_open_all_only_with_more_than_one_profile() {
    let (mut document, builtins, _) = sample();
    let count = |document: &ProfilesDocument| {
        selector_options(document, &builtins, &[])
            .iter()
            .filter_map(|option| match &option.action {
                SelectorAction::OpenGroup { count, .. } => Some(*count),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(count(&document), [2]);
    let db = document
        .profiles
        .iter()
        .find(|p| p.name == "db")
        .unwrap()
        .id
        .clone();
    document.delete_profile(&db);
    assert!(count(&document).is_empty());
}

#[test]
fn a_profile_row_carries_the_address_to_edit() {
    let (document, builtins, _) = sample();
    let options = selector_options(&document, &builtins, &[]);
    let web = options.iter().find(|option| option.name == "web").unwrap();
    assert_eq!(
        web.free_input_equivalent.as_deref(),
        Some("web.example.com")
    );
    assert_eq!(web.description, "web.example.com");
}

#[test]
fn a_single_step_wraps_and_a_page_stops_at_the_ends() {
    assert_eq!(move_selection(0, 5, -1), 4);
    assert_eq!(move_selection(4, 5, 1), 0);
    assert_eq!(move_selection(1, 5, 10), 4);
    assert_eq!(move_selection(3, 5, -10), 0);
    assert_eq!(move_selection(9, 5, 0), 4);
    assert_eq!(move_selection(2, 0, 1), 0);
}

#[test]
fn opening_a_group_takes_its_profiles_and_those_of_the_groups_in_it_but_not_hidden_ones() {
    let (mut document, _, _) = sample();
    document.groups.push(ProfileGroup {
        id: "inner".into(),
        name: "eu".into(),
        parent: "g".into(),
        ..Default::default()
    });
    stored(&mut document, "cache", "inner", "cache.example.com");
    let names = |document: &ProfilesDocument, group: &str| {
        let mut names: Vec<String> = group_profiles(document, group)
            .into_iter()
            .map(|profile| profile.name)
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(&document, "g"), ["cache", "db", "web"]);
    assert_eq!(names(&document, "inner"), ["cache"]);
    assert!(names(&document, "no such group").is_empty());

    let db = document
        .profiles
        .iter()
        .find(|p| p.name == "db")
        .unwrap()
        .id
        .clone();
    document.set_hidden(&db, true);
    assert_eq!(names(&document, "g"), ["cache", "web"]);
}

#[test]
fn a_colour_is_read_from_its_hexadecimal_forms_only() {
    assert_eq!(color_rgb("#0d6efd"), Some([0x0d, 0x6e, 0xfd]));
    assert_eq!(color_rgb(" #FFF "), Some([255, 255, 255]));
    assert_eq!(color_rgb("#a1c"), Some([0xaa, 0x11, 0xcc]));
    assert_eq!(color_rgb(""), None);
    assert_eq!(color_rgb("red"), None);
    assert_eq!(color_rgb("#12345"), None);
    assert_eq!(color_rgb("#gggggg"), None);
    assert_eq!(color_rgb("#ééé"), None);
}
