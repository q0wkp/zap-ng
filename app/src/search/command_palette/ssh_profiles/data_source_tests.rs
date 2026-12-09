// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use warp_search_core::item::SearchItem;
use zap_ng_ssh_manager::profiles::ProfilesDocument;

use super::*;

fn stored(document: &mut ProfilesDocument, name: &str, host: &str) -> Profile {
    let mut profile = Profile {
        name: name.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    profile.settings.user = Some("deploy".into());
    let id = document.write_profile(profile);
    document.profile(&id).expect("the profile written").clone()
}

fn built_in(alias: &str) -> Profile {
    let mut profile = Profile {
        id: format!("openssh-config:{alias}"),
        name: alias.into(),
        is_builtin: true,
        ..Default::default()
    };
    profile.settings.host = Some(alias.into());
    profile
}

fn names(items: &[SshProfileSearchItem]) -> Vec<&str> {
    items
        .iter()
        .map(|item| item.profile.name.as_str())
        .collect()
}

#[test]
fn the_users_and_the_built_in_profiles_are_listed_without_the_hidden_ones() {
    let directory = tempfile::tempdir().unwrap();
    let mut document = ProfilesDocument::default();
    stored(&mut document, "web", "web.example.com");
    let secret = stored(&mut document, "secret", "hidden.example.com");
    document.set_hidden(&secret.id, true);
    document.set_hidden("openssh-config:old", true);
    let profiles = SshProfiles::for_test_with(
        directory.path(),
        document,
        vec![built_in("box"), built_in("old")],
    );

    let listed = SshProfilesDataSource::listed(&profiles);
    let mut listed_names: Vec<&str> = listed
        .iter()
        .map(|(profile, _)| profile.name.as_str())
        .collect();
    listed_names.sort_unstable();
    assert_eq!(listed_names, ["box", "web"]);
}

#[test]
fn typing_matches_a_profiles_name_or_its_host() {
    let mut document = ProfilesDocument::default();
    let web = stored(&mut document, "web", "web.example.com");
    let db = stored(&mut document, "db", "10.0.0.7");
    let listed = |document: &ProfilesDocument| {
        [&web, &db]
            .into_iter()
            .map(|profile| {
                (
                    profile.clone(),
                    document.resolve(profile).description().to_string(),
                )
            })
            .collect::<Vec<_>>()
    };

    let all = SshProfilesDataSource::matching(listed(&document), "");
    assert_eq!(names(&all), ["web", "db"]);

    let by_name = SshProfilesDataSource::matching(listed(&document), "web");
    assert_eq!(names(&by_name), ["web"]);
    let by_host = SshProfilesDataSource::matching(listed(&document), "10.0");
    assert_eq!(names(&by_host), ["db"]);
    assert!(SshProfilesDataSource::matching(listed(&document), "zzz").is_empty());
}

#[test]
fn choosing_a_profile_asks_for_a_session_on_it() {
    let mut document = ProfilesDocument::default();
    let web = stored(&mut document, "web", "web.example.com");
    let items = SshProfilesDataSource::matching(vec![(web.clone(), String::new())], "");
    let CommandPaletteItemAction::OpenSshProfile { profile } = items[0].accept_result() else {
        panic!("expected a profile to open");
    };
    assert_eq!(*profile, web);
}
