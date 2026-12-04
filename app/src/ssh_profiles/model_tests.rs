// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use chrono::NaiveDateTime;
use zap_ng_ssh_manager::{AuthType, NodeKind, SshNode, SshServerInfo};

use super::*;

fn legacy() -> LegacyHosts {
    let mut server = SshServerInfo::new_default("s1".into());
    server.host = "web.lan".into();
    server.username = "deploy".into();
    server.auth_type = AuthType::Password;
    LegacyHosts {
        nodes: vec![SshNode {
            id: "s1".into(),
            parent_id: None,
            kind: NodeKind::Server,
            name: "web".into(),
            sort_order: 0,
            created_at: NaiveDateTime::default(),
            updated_at: NaiveDateTime::default(),
            is_collapsed: false,
        }],
        servers: vec![server],
        credentials: Vec::new(),
    }
}

fn paths(directory: &tempfile::TempDir) -> (PathBuf, PathBuf) {
    (
        directory.path().join(PROFILES_FILE_NAME),
        directory.path().join(STATE_FILE_NAME),
    )
}

#[test]
fn the_earlier_hosts_become_profiles_and_are_written_once() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    let model = SshProfiles::load(profiles.clone(), state.clone(), Some(legacy()), Vec::new());
    assert_eq!(model.document().profiles.len(), 1);
    assert_eq!(load_profiles(&profiles).unwrap(), *model.document());

    let written = std::fs::metadata(&profiles).unwrap().modified().unwrap();
    let again = SshProfiles::load(profiles.clone(), state, Some(legacy()), Vec::new());
    assert_eq!(again.document(), model.document());
    assert_eq!(
        std::fs::metadata(&profiles).unwrap().modified().unwrap(),
        written
    );
}

#[test]
fn a_profiles_file_that_cannot_be_read_is_never_overwritten() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    std::fs::write(&profiles, "[[profiles]\n").unwrap();
    let model = SshProfiles::load(profiles.clone(), state, Some(legacy()), Vec::new());
    assert!(model.load_error().is_some());
    assert!(model.document().profiles.is_empty());
    model.save();
    assert_eq!(std::fs::read_to_string(&profiles).unwrap(), "[[profiles]\n");
}

#[test]
fn a_profile_is_found_among_the_stored_and_the_built_in_ones() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    let model = SshProfiles::load(profiles, state, Some(legacy()), vec![template_profile()]);
    assert_eq!(
        model.find("s1").map(|profile| profile.name.as_str()),
        Some("web")
    );
    assert!(
        model
            .find(zap_ng_ssh_manager::profiles::TEMPLATE_PROFILE_ID)
            .is_some()
    );
    assert!(model.find("").is_none());
}

#[test]
fn a_migrated_profile_deleted_since_does_not_come_back() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    let mut model = SshProfiles::load(profiles.clone(), state.clone(), Some(legacy()), Vec::new());
    assert!(model.document.delete_profile("s1").is_some());
    model.save();

    let again = SshProfiles::load(profiles, state, Some(legacy()), Vec::new());
    assert!(again.document().profiles.is_empty());
}

fn stored(id: &str, group: &str) -> Profile {
    Profile {
        id: id.into(),
        name: id.into(),
        group: group.into(),
        ..Default::default()
    }
}

#[test]
fn deleting_a_profile_deletes_its_secrets_and_no_others() {
    use warpui::App;
    use zap_ng_ssh_manager::{SecretKind, SshSecretStore};

    use super::super::test_support::MemorySecretStore;

    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let secrets = MemorySecretStore::default();
        secrets.set("a", SecretKind::Password, "pw").unwrap();
        secrets.set("a", SecretKind::RootPassword, "root").unwrap();
        secrets.set("b", SecretKind::Password, "kept").unwrap();
        secrets.set("c", SecretKind::Passphrase, "words").unwrap();
        let store = secrets.clone();
        let path = directory.path().to_path_buf();
        let model = app.add_model(move |_| {
            let mut model = SshProfiles::for_test(&path, Vec::new(), Box::new(store));
            model
                .document
                .groups
                .push(zap_ng_ssh_manager::profiles::ProfileGroup {
                    id: "g".into(),
                    name: "prod".into(),
                    ..Default::default()
                });
            model.document.profiles = vec![stored("a", ""), stored("b", ""), stored("c", "g")];
            model.document.set_hidden("a", true);
            model
        });

        model.update(&mut app, |model, ctx| {
            // A profile that is not stored deletes nothing.
            model.delete_profile("nobody", ctx);
            assert_eq!(model.document().profiles.len(), 3);
            model.delete_profile("a", ctx);
            assert!(model.document().profile("a").is_none());
            assert!(!model.document().is_hidden("a"));
        });
        assert_eq!(secrets.count(), 2);
        assert!(secrets.get("b", SecretKind::Password).unwrap().is_some());

        model.update(&mut app, |model, ctx| model.delete_group("g", true, ctx));
        assert_eq!(secrets.count(), 1);
        model.read(&app, |model, _| {
            assert!(model.document().groups.is_empty());
            assert_eq!(model.document().profiles.len(), 1);
        });
    });
}

#[test]
fn the_hosts_of_an_imported_install_become_profiles_under_their_own_ids() {
    use warpui::App;

    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (profiles, state) = paths(&directory);
        let model = app.add_model({
            let (profiles, state) = (profiles.clone(), state.clone());
            move |_| SshProfiles::load(profiles, state, None, Vec::new())
        });

        // The secrets Zap saved are copied under these ids, so the profiles keep them.
        let added = model.update(&mut app, |model, ctx| {
            model.import_legacy_hosts(legacy(), ctx)
        });
        assert_eq!(added, 1);
        model.read(&app, |model, _| {
            let profile = model.find("s1").expect("the imported host");
            assert_eq!(profile.name, "web");
            assert_eq!(profile.settings.host.as_deref(), Some("web.lan"));
            assert_eq!(load_profiles(&profiles).unwrap(), *model.document());
        });

        // A second import of the same hosts adds nothing, also after a restart.
        let added = model.update(&mut app, |model, ctx| {
            model.import_legacy_hosts(legacy(), ctx)
        });
        assert_eq!(added, 0);
        let again = SshProfiles::load(profiles, state, Some(legacy()), Vec::new());
        assert_eq!(again.document().profiles.len(), 1);
    });
}
