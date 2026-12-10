// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::{ProfileGroup, template_profile};

fn profile(id: &str, name: &str, group: &str, host: &str) -> Profile {
    let mut profile = Profile {
        id: id.into(),
        name: name.into(),
        group: group.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    profile
}

fn group(id: &str, name: &str, parent: &str) -> ProfileGroup {
    ProfileGroup {
        id: id.into(),
        name: name.into(),
        parent: parent.into(),
        ..Default::default()
    }
}

fn imported(alias: &str) -> Profile {
    let mut profile = profile(&format!("openssh-config:{alias}"), alias, "Imported", alias);
    profile.is_builtin = true;
    profile
}

/// Ungrouped: solo. Work: web, then Work/Databases: db. Empty: nothing. Imported: box.
fn document() -> ProfilesDocument {
    ProfilesDocument {
        groups: vec![
            group("w", "Work", ""),
            group("d", "Databases", "w"),
            group("e", "Empty", ""),
        ],
        profiles: vec![
            profile("p-web", "web", "w", "web.lan"),
            profile("p-db", "db", "d", "db.lan"),
            profile("p-solo", "solo", "", "solo.example"),
        ],
        ..Default::default()
    }
}

fn builtins() -> Vec<Profile> {
    vec![template_profile(), imported("box")]
}

/// Each row as its depth and its group or profile id.
fn outline(rows: &[TreeRow]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            TreeRow::Group(group) => format!("{}:[{}]", group.depth, group.id),
            TreeRow::Profile(row) => format!("{}:{}", row.depth, row.profile.id),
        })
        .collect()
}

fn group_row<'a>(rows: &'a [TreeRow], id: &str) -> &'a TreeGroupRow {
    rows.iter()
        .find_map(|row| match row {
            TreeRow::Group(group) if group.id == id => Some(group),
            _ => None,
        })
        .unwrap()
}

#[test]
fn the_rows_list_each_group_then_its_profiles_then_the_groups_inside_it() {
    let rows = tree_rows(&document(), &builtins(), &ManagerState::default(), "");
    assert_eq!(
        outline(&rows),
        [
            "0:[ungrouped]",
            "1:p-solo",
            "0:[e]",
            "0:[w]",
            "1:p-web",
            "1:[d]",
            "2:p-db",
            "0:[imported]",
            "1:openssh-config:box",
        ]
    );
    assert_eq!(group_row(&rows, "w").count, 2);
    assert_eq!(group_row(&rows, "d").count, 1);
    assert_eq!(group_row(&rows, "e").count, 0);
    assert!(group_row(&rows, "w").editable);
    assert!(!group_row(&rows, "imported").editable);
    let TreeRow::Profile(web) = &rows[4] else {
        panic!("expected a profile row");
    };
    assert_eq!(web.description, "web.lan");
    assert_eq!(web.group, "w");
}

#[test]
fn a_folded_group_keeps_its_row_and_its_count_and_loses_the_rows_below_it() {
    let mut state = ManagerState::default();
    state.set_collapsed("w", true);
    let rows = tree_rows(&document(), &builtins(), &state, "");
    assert_eq!(
        outline(&rows),
        [
            "0:[ungrouped]",
            "1:p-solo",
            "0:[e]",
            "0:[w]",
            "0:[imported]",
            "1:openssh-config:box",
        ]
    );
    assert!(group_row(&rows, "w").collapsed);
    assert_eq!(group_row(&rows, "w").count, 2);
}

#[test]
fn a_filter_keeps_the_matches_and_opens_their_groups_without_unfolding_them() {
    let mut state = ManagerState::default();
    state.set_collapsed("w", true);
    state.set_collapsed("d", true);
    let rows = tree_rows(&document(), &builtins(), &state, " DB.L ");
    assert_eq!(outline(&rows), ["0:[w]", "1:[d]", "2:p-db"]);
    assert!(!group_row(&rows, "w").collapsed);
    // The count is the group's, not that of the matches.
    assert_eq!(group_row(&rows, "w").count, 2);
    // The folded state itself is as it was.
    assert!(state.is_collapsed("w"));

    assert!(tree_rows(&document(), &builtins(), &state, "nothing-like-it").is_empty());
}

#[test]
fn hidden_profiles_templates_and_unwanted_built_ins_are_left_out() {
    let mut document = document();
    document.set_hidden("p-web", true);
    document.set_hidden("openssh-config:box", true);
    let rows = tree_rows(&document, &builtins(), &ManagerState::default(), "");
    assert_eq!(
        outline(&rows),
        [
            "0:[ungrouped]",
            "1:p-solo",
            "0:[e]",
            "0:[w]",
            "1:[d]",
            "2:p-db"
        ]
    );

    let mut document = self::document();
    document.options.show_builtin_profiles = false;
    let rows = tree_rows(&document, &builtins(), &ManagerState::default(), "");
    assert!(!outline(&rows).iter().any(|row| row.contains("imported")));
    assert!(!outline(&rows).iter().any(|row| row.contains("template")));
}

#[test]
fn a_profile_shows_the_colour_it_inherits() {
    let mut document = document();
    document.groups[0].defaults.color = Some("#0275d8".into());
    let rows = tree_rows(&document, &[], &ManagerState::default(), "");
    let TreeRow::Profile(web) = &rows[4] else {
        panic!("expected a profile row");
    };
    assert_eq!(web.color, "#0275d8");
}

#[test]
fn the_tree_is_empty_without_profiles_and_groups_of_the_users() {
    let empty = ProfilesDocument::default();
    let rows = tree_rows(&empty, &[template_profile()], &ManagerState::default(), "");
    assert_eq!(outline(&rows), ["0:[ungrouped]"]);
    assert!(tree_is_empty(&rows));

    let mut only_a_group = ProfilesDocument::default();
    only_a_group.groups.push(group("g", "Work", ""));
    let rows = tree_rows(&only_a_group, &[], &ManagerState::default(), "");
    assert!(!tree_is_empty(&rows));

    let rows = tree_rows(&empty, &builtins(), &ManagerState::default(), "");
    assert!(!tree_is_empty(&rows));
}

#[test]
fn the_selection_moves_row_by_row_and_stops_at_the_ends() {
    let rows = tree_rows(&document(), &[], &ManagerState::default(), "");
    let first = TreeRowId::Group("ungrouped".into());
    let second = TreeRowId::Profile("p-solo".into());
    let last = TreeRowId::Profile("p-db".into());
    assert_eq!(move_tree_selection(&rows, None, 1), Some(first.clone()));
    assert_eq!(move_tree_selection(&rows, None, -1), Some(last.clone()));
    assert_eq!(
        move_tree_selection(&rows, Some(&first), 1),
        Some(second.clone())
    );
    assert_eq!(
        move_tree_selection(&rows, Some(&second), -1),
        Some(first.clone())
    );
    assert_eq!(
        move_tree_selection(&rows, Some(&first), -1),
        Some(first.clone())
    );
    assert_eq!(move_tree_selection(&rows, Some(&last), 1), Some(last));
    // A selection that is no longer listed starts over.
    let gone = TreeRowId::Profile("gone".into());
    assert_eq!(move_tree_selection(&rows, Some(&gone), 1), Some(first));
    assert_eq!(move_tree_selection(&[], None, 1), None);
}

#[test]
fn a_row_stands_under_its_group() {
    let rows = tree_rows(&document(), &[], &ManagerState::default(), "");
    assert_eq!(
        parent_row(&rows, &TreeRowId::Profile("p-db".into())),
        Some(TreeRowId::Group("d".into()))
    );
    assert_eq!(
        parent_row(&rows, &TreeRowId::Group("d".into())),
        Some(TreeRowId::Group("w".into()))
    );
    assert_eq!(parent_row(&rows, &TreeRowId::Group("w".into())), None);
}

#[test]
fn a_profile_can_be_moved_to_every_group_of_the_users() {
    let targets = move_targets(&document());
    let listed: Vec<(&str, String)> = targets
        .iter()
        .map(|(id, path)| (id.as_str(), path.join("/")))
        .collect();
    // By the names on the path, a group right before the groups inside it.
    assert_eq!(
        listed,
        [
            ("e", "Empty".to_string()),
            ("w", "Work".to_string()),
            ("d", "Work/Databases".to_string())
        ]
    );
    assert!(move_targets(&ProfilesDocument::default()).is_empty());
}
