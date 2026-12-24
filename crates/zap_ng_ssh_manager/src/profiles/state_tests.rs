// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn profile(name: &str, group: &str) -> Profile {
    Profile {
        name: name.into(),
        group: group.into(),
        ..Default::default()
    }
}

#[test]
fn the_newest_launch_comes_first_and_the_list_is_cut_to_the_limit() {
    let mut state = ManagerState::default();
    for name in ["a", "b", "c", "d"] {
        state.note_launch(&profile(name, ""), 3);
    }
    let names: Vec<&str> = state.recent.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["d", "c", "b"]);
}

#[test]
fn launching_again_moves_the_entry_of_that_group_and_name_to_the_front() {
    let mut state = ManagerState::default();
    state.note_launch(&profile("a", "g"), 3);
    state.note_launch(&profile("a", ""), 3);
    state.note_launch(&profile("a", "g"), 3);
    let entries: Vec<(&str, &str)> = state
        .recent
        .iter()
        .map(|p| (p.name.as_str(), p.group.as_str()))
        .collect();
    assert_eq!(entries, [("a", "g"), ("a", "")]);
}

#[test]
fn a_limit_of_zero_keeps_nothing() {
    let mut state = ManagerState::default();
    state.note_launch(&profile("a", ""), 3);
    state.note_launch(&profile("b", ""), 0);
    assert!(state.recent.is_empty());
}

#[test]
fn folding_is_kept_per_group() {
    let mut state = ManagerState::default();
    assert!(!state.is_collapsed("g"));
    state.set_collapsed("g", true);
    assert!(state.is_collapsed("g"));
    state.set_collapsed("g", false);
    assert!(state.collapsed.is_empty());
}

#[test]
fn what_others_keep_in_the_file_stays() {
    let text = "migrated = [\"a\", \"b\"]\n\n[[recent]]\nname = \"web\"\n\n[collapsed]\ng = true\n";
    let mut state: ManagerState = toml::from_str(text).unwrap();
    assert!(state.is_collapsed("g"));
    state.set_collapsed("g", false);
    state.note_launch(&profile("db", ""), 3);
    let written = toml::to_string(&state).unwrap();
    let read: toml::Table = written.parse().unwrap();
    assert_eq!(read["migrated"], toml::Value::from(vec!["a", "b"]));
    assert_eq!(read["recent"].as_array().unwrap().len(), 2);
    assert_eq!(toml::from_str::<ManagerState>(&written).unwrap(), state);
}
