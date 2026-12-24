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

#[test]
fn a_profile_inherits_global_then_its_own_group() {
    let mut document = ProfilesDocument::default();
    document.defaults.port = Some(2200);
    document.defaults.user = Some("global".into());
    let mut prod = group("g", "prod", "");
    prod.defaults.user = Some("deploy".into());
    document.groups.push(prod);

    let ungrouped = document.resolve(&profile("a", ""));
    assert_eq!(
        (ungrouped.settings.port, ungrouped.settings.user.as_str()),
        (2200, "global")
    );
    let grouped = document.resolve(&profile("b", "g"));
    assert_eq!(
        (grouped.settings.port, grouped.settings.user.as_str()),
        (2200, "deploy")
    );
    let mut own = profile("c", "g");
    own.settings.user = Some("me".into());
    assert_eq!(document.resolve(&own).settings.user, "me");
}

#[test]
fn the_groups_above_a_profiles_group_give_it_nothing() {
    let mut document = ProfilesDocument::default();
    let mut outer = group("outer", "outer", "");
    outer.defaults.port = Some(9);
    document.groups.push(outer);
    document.groups.push(group("inner", "inner", "outer"));
    assert_eq!(document.resolve(&profile("a", "inner")).settings.port, 22);
}

#[test]
fn inheritance_can_stop_before_the_global_or_the_group_defaults() {
    let mut document = ProfilesDocument::default();
    document.defaults.port = Some(2200);
    let mut prod = group("g", "prod", "");
    prod.defaults.port = Some(2300);
    document.groups.push(prod);
    assert_eq!(document.inherited("g", false, false).port, 2300);
    assert_eq!(document.inherited("g", false, true).port, 2200);
    assert_eq!(document.inherited("g", true, false).port, 22);
}

#[test]
fn writing_a_profile_gives_a_new_one_an_id_and_replaces_a_stored_one() {
    let mut document = ProfilesDocument::default();
    let id = document.write_profile(profile("a", ""));
    assert!(!id.is_empty());
    let mut changed = document.profile(&id).unwrap().clone();
    changed.name = "b".into();
    assert_eq!(document.write_profile(changed), id);
    assert_eq!(document.profiles.len(), 1);
    assert_eq!(document.profiles[0].name, "b");
}

#[test]
fn deleting_a_profile_also_unhides_its_id() {
    let mut document = ProfilesDocument::default();
    let id = document.write_profile(profile("a", ""));
    document.set_hidden(&id, true);
    assert!(document.is_hidden(&id));
    assert_eq!(
        document.delete_profile(&id).map(|p| p.name),
        Some("a".into())
    );
    assert!(!document.is_hidden(&id));
    assert!(document.delete_profile(&id).is_none());
}

#[test]
fn a_new_profile_is_named_by_what_it_starts_from() {
    let document = ProfilesDocument::default();
    let from_template = document.new_profile_from(&template_profile());
    assert_eq!(from_template.name, "");
    assert!(from_template.id.is_empty());
    assert!(!from_template.is_template && !from_template.is_builtin);

    let mut stored = profile("web", "g");
    stored.id = "x".into();
    let copy = document.new_profile_from(&stored);
    assert_eq!((copy.name.as_str(), copy.group.as_str()), ("web copy", "g"));
    assert!(copy.id.is_empty());

    let copy = document.new_profile_from(&imported("db"));
    assert_eq!(copy.name, "db (.ssh/config)");
    assert!(copy.group.is_empty());
    assert!(copy.openssh_alias.is_none());
}

#[test]
fn a_group_cannot_be_put_into_itself_or_below_itself() {
    let mut document = ProfilesDocument {
        groups: vec![
            group("a", "a", ""),
            group("b", "b", "a"),
            group("c", "c", "b"),
            group("d", "d", ""),
        ],
        ..Default::default()
    };
    let ids: Vec<&str> = document
        .valid_parents("a")
        .iter()
        .map(|g| g.id.as_str())
        .collect();
    assert_eq!(ids, ["d"]);
    let mut moved = group("a", "a", "c");
    moved.name = "renamed".into();
    document.write_group(moved);
    let stored = document.group("a").unwrap();
    assert_eq!(
        (stored.name.as_str(), stored.parent.as_str()),
        ("renamed", "")
    );
}

#[test]
fn a_new_group_gets_an_id() {
    let mut document = ProfilesDocument::default();
    let id = document.write_group(group("new", "g", ""));
    assert_ne!(id, "new");
    assert_eq!(document.group(&id).map(|g| g.name.as_str()), Some("g"));
}

#[test]
fn deleting_a_group_keeps_or_deletes_its_own_profiles_and_frees_its_subgroups() {
    let build = || {
        let mut document = ProfilesDocument {
            groups: vec![group("a", "a", ""), group("b", "b", "a")],
            ..Default::default()
        };
        document.write_profile(profile("in-a", "a"));
        document.write_profile(profile("in-b", "b"));
        document
    };
    let mut kept = build();
    assert!(kept.delete_group("a", false).is_empty());
    assert_eq!(
        kept.profiles
            .iter()
            .find(|p| p.name == "in-a")
            .unwrap()
            .group,
        ""
    );
    assert_eq!(
        kept.profiles
            .iter()
            .find(|p| p.name == "in-b")
            .unwrap()
            .group,
        "b"
    );
    assert_eq!(kept.group("b").unwrap().parent, "");
    assert!(kept.group("a").is_none());

    let mut deleted = build();
    let removed = deleted.delete_group("a", true);
    assert_eq!(removed.len(), 1);
    assert_eq!(deleted.profiles.len(), 1);
    assert_eq!(deleted.profiles[0].name, "in-b");
}

#[test]
fn a_group_path_runs_from_the_top() {
    let document = ProfilesDocument {
        groups: vec![group("a", "prod", ""), group("b", "eu", "a")],
        ..Default::default()
    };
    assert_eq!(document.group_path("b"), ["prod", "eu"]);
    assert!(document.group_path("").is_empty());
}

#[test]
fn the_tree_lists_ungrouped_then_user_groups_then_made_up_ones() {
    let mut document = ProfilesDocument {
        groups: vec![
            group("z", "zeta", ""),
            group("a", "Alpha", ""),
            group("n", "nested", "z"),
            group("o", "orphan", "gone"),
        ],
        ..Default::default()
    };
    document.write_profile(profile("loose", ""));
    document.write_profile(profile("in-nested", "n"));
    document.write_profile(profile("b", "a"));
    document.write_profile(profile("A", "a"));
    let tree = document.group_tree(&[template_profile(), imported("db")]);
    let names: Vec<&str> = tree.iter().map(|node| node.name.as_str()).collect();
    assert_eq!(
        names,
        ["", "Alpha", "orphan", "zeta", "Imported from .ssh/config"]
    );
    assert_eq!(tree[0].id, UNGROUPED_ID);
    assert!(!tree[0].editable && tree[1].editable && !tree[4].editable);
    assert_eq!(tree[0].profiles[0].name, "loose");
    let alpha: Vec<&str> = tree[1].profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(alpha, ["A", "b"]);
    assert_eq!(tree[3].children[0].profiles[0].name, "in-nested");
    assert_eq!(tree[3].all_profiles().len(), 1);
    // The template is in no group of the tree.
    assert!(
        tree.iter()
            .all(|node| node.all_profiles().iter().all(|p| !p.is_template))
    );
}

#[test]
fn jump_host_choices_are_the_stored_profiles_by_label() {
    let mut document = ProfilesDocument {
        groups: vec![group("g", "prod", "")],
        ..Default::default()
    };
    document.write_profile(profile("web", "g"));
    document.write_profile(profile("bastion", ""));
    let labels: Vec<String> = document
        .jump_host_choices()
        .into_iter()
        .map(|c| c.1)
        .collect();
    assert_eq!(labels, ["bastion", "prod / web"]);
}

#[test]
fn the_filter_looks_at_name_and_description_without_case() {
    let web = profile("Web", "");
    assert!(ProfilesDocument::matches_filter(&web, "10.0.0.1", "web"));
    assert!(ProfilesDocument::matches_filter(&web, "10.0.0.1", "0.0.1"));
    assert!(!ProfilesDocument::matches_filter(&web, "10.0.0.1", "db"));
}

#[test]
fn a_profile_saved_without_a_name_is_named_after_its_address() {
    let document = ProfilesDocument::default();
    let mut unnamed = profile("", "");
    unnamed.settings.host = Some("example.com".into());
    let resolved = document.resolve(&unnamed);
    assert_eq!(resolved.suggested_name(), "root@example.com:22");
    assert_eq!(resolved.description(), "example.com");
}

#[test]
fn who_logs_in_to_a_host_of_sshs_configuration_is_not_the_default_user() {
    let mut document = ProfilesDocument::default();
    document.defaults.user = Some("global".into());
    // Its command names no user, so that ssh decides.
    assert_eq!(document.resolve(&imported("box")).settings.user, "");
    let mut named = imported("box");
    named.settings.user = Some("me".into());
    assert_eq!(document.resolve(&named).settings.user, "me");
    // A stored profile's command names the default.
    assert_eq!(document.resolve(&profile("a", "")).settings.user, "global");
    assert_eq!(
        ProfilesDocument::default()
            .resolve(&profile("a", ""))
            .settings
            .user,
        "root"
    );
}
