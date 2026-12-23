// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use zap_ng_ssh_manager::profiles::{PROFILE_FILE_NAME, PROFILES_DIRECTORY_NAME, load_profiles};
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
        }],
        servers: vec![server],
        credentials: Vec::new(),
    }
}

fn paths(directory: &tempfile::TempDir) -> (PathBuf, PathBuf) {
    (
        directory.path().join(SSH_DIRECTORY_NAME),
        directory.path().join(STATE_FILE_NAME),
    )
}

/// The file of the profile whose directory is `name`.
fn profile_file(root: &std::path::Path, name: &str) -> PathBuf {
    root.join(PROFILES_DIRECTORY_NAME)
        .join(name)
        .join(PROFILE_FILE_NAME)
}

#[test]
fn the_earlier_hosts_become_profiles_and_are_written_once() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    let model = SshProfiles::load(
        profiles.clone(),
        state.clone(),
        Some(legacy()),
        Vec::new(),
        None,
    );
    assert_eq!(model.document().profiles.len(), 1);
    assert_eq!(load_profiles(&profiles).unwrap(), *model.document());

    let file = profile_file(&profiles, "web");
    let written = std::fs::metadata(&file).unwrap().modified().unwrap();
    let again = SshProfiles::load(profiles.clone(), state, Some(legacy()), Vec::new(), None);
    assert_eq!(again.document(), model.document());
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        written
    );
}

#[test]
fn a_manager_file_that_cannot_be_read_is_never_overwritten() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    let manager = profiles.join("manager.toml");
    std::fs::create_dir_all(&profiles).unwrap();
    std::fs::write(&manager, "[[groups]\n").unwrap();
    let mut model = SshProfiles::load(profiles, state, Some(legacy()), Vec::new(), None);
    assert!(matches!(model.load_error(), Some(LoadError::Unreadable(_))));
    assert!(model.document().profiles.is_empty());
    model.document.profiles.push(stored("n", ""));
    model.save();
    assert_eq!(std::fs::read_to_string(&manager).unwrap(), "[[groups]\n");
}

/// A directory made now would be taken for the converted one on the next start, and the
/// profiles of the earlier version would be gone.
#[test]
fn nothing_is_written_until_the_profiles_of_an_earlier_version_are_converted() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    let openssh = Profile {
        id: "b".to_string(),
        name: "bastion".to_string(),
        openssh_alias: Some("bastion".to_string()),
        ..Default::default()
    };
    let mut model = SshProfiles::load(
        profiles.clone(),
        state,
        Some(legacy()),
        vec![openssh.clone()],
        Some("line 3".to_owned()),
    );
    assert_eq!(
        model.load_error(),
        Some(&LoadError::NotConverted("line 3".to_owned()))
    );
    model.document.profiles.push(stored("n", ""));
    model.save();
    let memory = crate::ssh_profiles::memory::memory_file_to_edit(&openssh, &model);
    assert_eq!(memory, None);
    assert!(!profiles.exists());
}

/// A download of the settings sync brings the profiles in the present form.
#[test]
fn a_profiles_directory_that_is_there_counts_whatever_was_not_converted() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    let document = ProfilesDocument {
        profiles: vec![stored("n", "")],
        ..Default::default()
    };
    zap_ng_ssh_manager::profiles::save_profiles(&profiles, &document).unwrap();
    let model = SshProfiles::load(profiles, state, None, Vec::new(), Some("line 3".to_owned()));
    assert_eq!(model.load_error(), None);
    assert_eq!(model.document(), &document);
}

#[test]
fn a_damaged_profile_is_reported_and_the_others_stay_usable() {
    use warpui::App;

    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (profiles, state) = paths(&directory);
        let document = ProfilesDocument {
            profiles: vec![stored("a", ""), stored("b", "")],
            ..Default::default()
        };
        zap_ng_ssh_manager::profiles::save_profiles(&profiles, &document).unwrap();
        let damaged = profile_file(&profiles, "b");
        std::fs::write(&damaged, "name = \"b\n").unwrap();

        let model = app.add_model({
            let profiles = profiles.clone();
            move |_| SshProfiles::load(profiles, state, None, Vec::new(), None)
        });
        model.update(&mut app, |model, ctx| {
            assert!(model.load_error().is_none());
            assert_eq!(model.document().profiles.len(), 1);
            assert_eq!(model.unreadable().len(), 1);
            assert_eq!(model.unreadable()[0].directory, "b");
            // The others are still written, and the damaged file is left as it is.
            model.update(ctx, |document| {
                document.profiles[0].settings.port = Some(2200)
            });
        });
        assert_eq!(std::fs::read_to_string(&damaged).unwrap(), "name = \"b\n");
        assert_eq!(
            load_profiles(&profiles).unwrap().profiles[0].settings.port,
            Some(2200)
        );

        // Repaired by hand, it is read again without a restart.
        std::fs::write(&damaged, "id = \"b\"\nname = \"b\"\n").unwrap();
        model.update(&mut app, |model, ctx| {
            assert!(model.reload(ctx));
            assert!(model.unreadable().is_empty());
            assert_eq!(model.document().profiles.len(), 2);
            // Nothing changed since: the views are not told again.
            assert!(!model.reload(ctx));
        });
    });
}

#[test]
fn a_change_to_a_memory_file_is_told_once_and_apart_from_the_profiles() {
    use warpui::App;
    use zap_ng_ssh_manager::profiles::MemoryOwner;

    use crate::ssh_profiles::memory::{memory_file_to_edit, memory_path_of_profile};

    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (profiles, state) = paths(&directory);
        let document = ProfilesDocument {
            profiles: vec![stored("a", "")],
            ..Default::default()
        };
        zap_ng_ssh_manager::profiles::save_profiles(&profiles, &document).unwrap();
        let alias = Profile {
            id: "openssh-config:x".into(),
            name: "bastion".into(),
            is_builtin: true,
            openssh_alias: Some("bastion".into()),
            ..Default::default()
        };

        let model = app.add_model({
            let profiles = profiles.clone();
            let builtins = vec![template_profile(), alias.clone()];
            move |_| SshProfiles::load(profiles, state, None, builtins, None)
        });
        model.update(&mut app, |model, ctx| {
            let a = model.find("a").unwrap().clone();
            let file = memory_file_to_edit(&a, model).unwrap();
            assert_eq!(
                file,
                profile_file(&profiles, "a").with_file_name("memory.md")
            );
            // An empty file, made for the editor, is no change.
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
            assert!(!model.reload(ctx));

            std::fs::write(&file, "- the disk is small\n").unwrap();
            assert!(model.reload(ctx));
            assert!(!model.reload(ctx));

            // A host of ~/.ssh/config gets its directory with its memory file; the
            // template has none.
            let file = memory_file_to_edit(&alias, model).unwrap();
            assert_eq!(
                Some(file.clone()),
                model.memory_path(&MemoryOwner::OpenSsh("bastion".into()))
            );
            assert!(file.ends_with("openssh/bastion/memory.md"));
            assert_eq!(memory_path_of_profile(&template_profile(), model), None);

            // Deleting the profile takes its memory along, as part of that change.
            model.update(ctx, |document| document.profiles.clear());
            assert!(!profile_file(&profiles, "a").parent().unwrap().exists());
            assert!(!model.reload(ctx));
        });
    });
}

#[test]
fn a_profile_is_found_among_the_stored_and_the_built_in_ones() {
    let directory = tempfile::tempdir().unwrap();
    let (profiles, state) = paths(&directory);
    let model = SshProfiles::load(
        profiles,
        state,
        Some(legacy()),
        vec![template_profile()],
        None,
    );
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
    let mut model = SshProfiles::load(
        profiles.clone(),
        state.clone(),
        Some(legacy()),
        Vec::new(),
        None,
    );
    assert!(model.document.delete_profile("s1").is_some());
    model.save();

    let again = SshProfiles::load(profiles, state, Some(legacy()), Vec::new(), None);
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
            move |_| SshProfiles::load(profiles, state, None, Vec::new(), None)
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
        let again = SshProfiles::load(profiles, state, Some(legacy()), Vec::new(), None);
        assert_eq!(again.document().profiles.len(), 1);
    });
}
