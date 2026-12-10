// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::{ProfileGroup, UNGROUPED_ID};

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
    Profile {
        id: format!("openssh-config:{alias}"),
        name: format!("{alias} (.ssh/config)"),
        group: "Imported from .ssh/config".into(),
        is_builtin: true,
        openssh_alias: Some(alias.into()),
        ..Default::default()
    }
}

/// Ungrouped: `solo`. Group `prod` with `web` and `db`, and inside it the group `eu` with
/// `paris`. An empty group `spare`.
fn document() -> ProfilesDocument {
    ProfilesDocument {
        groups: vec![
            group("g-prod", "prod", ""),
            group("g-eu", "eu", "g-prod"),
            group("g-spare", "spare", ""),
        ],
        profiles: vec![
            profile("p-solo", "solo", "", "solo.lan"),
            profile("p-web", "web", "g-prod", "web.lan"),
            profile("p-db", "db", "g-prod", "db.lan"),
            profile("p-paris", "paris", "g-eu", "paris.example"),
        ],
        ..Default::default()
    }
}

fn settings_list(filter: &str) -> ListOptions<'_> {
    ListOptions {
        filter,
        show_hidden: true,
        keep_empty_groups: true,
    }
}

/// The rows as short strings: `depth:group-id(count)` with `-` after a folded one, and
/// `depth:profile-name`.
fn outline(rows: &[ListRow]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            ListRow::Group(group) => format!(
                "{}:{}({}){}",
                group.depth,
                group.id,
                group.count,
                if group.collapsed { "-" } else { "" }
            ),
            ListRow::Profile(row) => format!("{}:{}", row.depth, row.profile.name),
        })
        .collect()
}

#[test]
fn the_rows_follow_the_group_tree_with_depths_and_counts() {
    let builtins = vec![crate::profiles::template_profile(), imported("bastion")];
    let rows = list_rows(
        &document(),
        &builtins,
        &ManagerState::default(),
        settings_list(""),
    );
    assert_eq!(
        outline(&rows),
        [
            "0:ungrouped(1)",
            "1:solo",
            "0:g-prod(3)",
            "1:db",
            "1:web",
            "1:g-eu(1)",
            "2:paris",
            "0:g-spare(0)",
            "0:imported-from-ssh-config(1)",
            "1:bastion (.ssh/config)",
        ]
    );
    let ListRow::Group(ungrouped) = &rows[0] else {
        panic!("the first row is a group");
    };
    assert_eq!(
        (ungrouped.id.as_str(), ungrouped.editable),
        (UNGROUPED_ID, false)
    );
    let ListRow::Group(prod) = &rows[2] else {
        panic!("the third row is a group");
    };
    assert!(prod.editable);
}

#[test]
fn a_profile_row_says_who_logs_in_where_and_where_it_comes_from() {
    let mut document = document();
    document.defaults.user = Some("deploy".into());
    document.defaults.color = Some("#5cb85c".into());
    let builtins = vec![imported("bastion")];
    let rows = list_rows(
        &document,
        &builtins,
        &ManagerState::default(),
        settings_list(""),
    );
    let profiles: Vec<&ProfileRow> = rows
        .iter()
        .filter_map(|row| match row {
            ListRow::Profile(row) => Some(row),
            ListRow::Group(_) => None,
        })
        .collect();
    assert_eq!(profiles[0].description, "solo.lan");
    assert_eq!(profiles[0].color, "#5cb85c");
    assert_eq!(profiles[0].origin, ProfileOrigin::Stored);
    assert_eq!(profiles.last().unwrap().origin, ProfileOrigin::Imported);
}

#[test]
fn a_folded_group_keeps_its_row_and_count_and_drops_what_is_inside() {
    let mut state = ManagerState::default();
    state.set_collapsed("g-prod", true);
    let rows = list_rows(&document(), &[], &state, settings_list(""));
    assert_eq!(
        outline(&rows),
        ["0:ungrouped(1)", "1:solo", "0:g-prod(3)-", "0:g-spare(0)"]
    );
}

#[test]
fn a_filter_lists_the_matches_with_their_groups_open() {
    let mut state = ManagerState::default();
    state.set_collapsed("g-prod", true);
    let before = state.clone();
    // The name matches without regard to case, and so does the description.
    let rows = list_rows(&document(), &[], &state, settings_list("WEB"));
    // Groups without a match are left out, the empty ones the settings list keeps included.
    assert_eq!(outline(&rows), ["0:g-prod(3)", "1:web"]);
    let rows = list_rows(&document(), &[], &state, settings_list("example"));
    assert!(outline(&rows).contains(&"2:paris".to_string()));
    assert_eq!(state, before);
}

#[test]
fn a_list_that_drops_empty_groups_keeps_the_groups_above_a_match() {
    let options = ListOptions {
        filter: "paris",
        show_hidden: false,
        keep_empty_groups: false,
    };
    let rows = list_rows(&document(), &[], &ManagerState::default(), options);
    assert_eq!(outline(&rows), ["0:g-prod(3)", "1:g-eu(1)", "2:paris"]);

    // Folded, the group above the match still stands for it.
    let mut state = ManagerState::default();
    state.set_collapsed("g-prod", true);
    let unfiltered = ListOptions {
        filter: "",
        ..options
    };
    let rows = list_rows(&document(), &[], &state, unfiltered);
    assert_eq!(outline(&rows), ["0:ungrouped(1)", "1:solo", "0:g-prod(3)-"]);
}

#[test]
fn hidden_profiles_are_listed_only_where_asked_for() {
    let mut document = document();
    document.set_hidden("p-web", true);
    let rows = list_rows(&document, &[], &ManagerState::default(), settings_list(""));
    let web = rows
        .iter()
        .find_map(|row| match row {
            ListRow::Profile(row) if row.profile.id == "p-web" => Some(row),
            _ => None,
        })
        .unwrap();
    assert!(web.hidden);

    let tree = ListOptions {
        filter: "",
        show_hidden: false,
        keep_empty_groups: false,
    };
    let rows = list_rows(&document, &[], &ManagerState::default(), tree);
    assert_eq!(
        outline(&rows),
        [
            "0:ungrouped(1)",
            "1:solo",
            "0:g-prod(2)",
            "1:db",
            "1:g-eu(1)",
            "2:paris"
        ]
    );
}

#[test]
fn a_new_profile_starts_from_the_template_or_a_profile_that_is_not_hidden() {
    let mut document = document();
    document.set_hidden("p-db", true);
    let builtins = vec![crate::profiles::template_profile(), imported("bastion")];
    let (templates, others) = base_profile_choices(&document, &builtins);
    assert_eq!(templates.len(), 1);
    assert!(templates[0].profile.is_template);
    assert!(templates[0].group_path.is_empty());

    let names: Vec<&str> = others
        .iter()
        .map(|choice| choice.profile.name.as_str())
        .collect();
    assert_eq!(names, ["paris", "web", "solo", "bastion (.ssh/config)"]);
    assert_eq!(others[0].group_path, ["prod", "eu"]);
    assert_eq!(others[0].description, "paris.example");
    assert!(others[2].group_path.is_empty());
    assert_eq!(others[3].group_path, ["Imported from .ssh/config"]);
}

#[test]
fn a_group_counts_the_same_in_the_settings_list_and_in_the_tree() {
    // One profile of `prod` is hidden: the settings list shows it and the tree does not,
    // and both count the group's two others, the one in `eu` included.
    let mut document = document();
    document.set_hidden("p-web", true);
    let state = ManagerState::default();
    let listed: Vec<(String, usize)> = list_rows(&document, &[], &state, settings_list(""))
        .into_iter()
        .filter_map(|row| match row {
            ListRow::Group(group) => Some((group.id, group.count)),
            ListRow::Profile(_) => None,
        })
        .collect();
    let in_tree: Vec<(String, usize)> = crate::profiles::tree_rows(&document, &[], &state, "")
        .into_iter()
        .filter_map(|row| match row {
            crate::profiles::TreeRow::Group(group) => Some((group.id, group.count)),
            crate::profiles::TreeRow::Profile(_) => None,
        })
        .collect();
    assert_eq!(listed, in_tree);
    assert!(listed.contains(&("g-prod".to_string(), 2)));
    assert_eq!(document.group_count(&document.group_tree(&[])[1]), 2);
}
