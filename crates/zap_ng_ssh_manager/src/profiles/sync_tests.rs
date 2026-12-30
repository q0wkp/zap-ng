// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::document::{Profile, SharedCredential};
use crate::profiles::questions::passphrase_slot;
use crate::profiles::store::SSH_DIRECTORY_NAME;
use crate::secrets::test_support::InMemorySecretStore;

fn document() -> ProfilesDocument {
    let mut document = ProfilesDocument::default();
    let mut profile = Profile {
        id: "p".into(),
        name: "web".into(),
        ..Default::default()
    };
    profile.settings.host = Some("web.lan".into());
    profile.settings.private_keys = Some(vec!["/keys/id".into()]);
    document.profiles.push(profile);
    document.credentials.push(SharedCredential {
        id: "c".into(),
        label: "ops".into(),
        ..Default::default()
    });
    document
}

fn machine(directory: &tempfile::TempDir, name: &str) -> ProfilesSyncProvider<InMemorySecretStore> {
    ProfilesSyncProvider::new(
        directory.path().join(name).join(SSH_DIRECTORY_NAME),
        InMemorySecretStore::default(),
    )
}

fn secret(
    provider: &ProfilesSyncProvider<InMemorySecretStore>,
    owner: &str,
    kind: SecretKind,
) -> Option<String> {
    provider
        .store
        .get(owner, kind)
        .unwrap()
        .map(|secret| secret.to_string())
}

#[test]
fn the_profiles_and_their_secrets_reach_another_machine() {
    let directory = tempfile::tempdir().unwrap();
    let here = machine(&directory, "here");
    save_profiles(&here.path, &document()).unwrap();
    here.store.set("p", SecretKind::Password, "pw").unwrap();
    here.store
        .set("p", SecretKind::RootPassword, "root")
        .unwrap();
    here.store
        .set("c", SecretKind::OneKeyPassword, "shared")
        .unwrap();
    let (key, kind) = passphrase_slot("/keys/id");
    here.store.set(&key, kind, "key-words").unwrap();

    let data = here.collect_data("token").unwrap();
    assert!(!data.to_string().contains("\"pw\""));
    assert!(!data.to_string().contains("key-words"));

    let there = machine(&directory, "there");
    there.apply_data("token", &data).unwrap();
    assert_eq!(load_profiles(&there.path).unwrap(), document());
    assert_eq!(
        secret(&there, "p", SecretKind::Password).as_deref(),
        Some("pw")
    );
    assert_eq!(
        secret(&there, "p", SecretKind::RootPassword).as_deref(),
        Some("root")
    );
    assert_eq!(
        secret(&there, "c", SecretKind::OneKeyPassword).as_deref(),
        Some("shared")
    );
    assert_eq!(secret(&there, &key, kind).as_deref(), Some("key-words"));
}

#[test]
fn a_wrong_token_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let here = machine(&directory, "here");
    save_profiles(&here.path, &document()).unwrap();
    here.store.set("p", SecretKind::Password, "pw").unwrap();
    let data = here.collect_data("token").unwrap();

    let there = machine(&directory, "there");
    there.store.set("p", SecretKind::Password, "kept").unwrap();
    assert!(there.apply_data("other", &data).is_err());
    assert!(!there.path.exists());
    assert_eq!(
        secret(&there, "p", SecretKind::Password).as_deref(),
        Some("kept")
    );
}

#[test]
fn a_secret_removed_on_one_machine_is_removed_on_the_other() {
    let directory = tempfile::tempdir().unwrap();
    let here = machine(&directory, "here");
    save_profiles(&here.path, &document()).unwrap();
    let data = here.collect_data("token").unwrap();

    let there = machine(&directory, "there");
    let mut old = document();
    old.profiles.push(Profile {
        id: "gone".into(),
        name: "old".into(),
        ..Default::default()
    });
    save_profiles(&there.path, &old).unwrap();
    there.store.set("p", SecretKind::Password, "stale").unwrap();
    there
        .store
        .set("gone", SecretKind::Password, "stale")
        .unwrap();
    there.apply_data("token", &data).unwrap();
    assert_eq!(there.store.count(), 0);
    assert_eq!(load_profiles(&there.path).unwrap(), document());
}

#[test]
fn the_slots_cover_profiles_credentials_and_keys() {
    let mut document = document();
    document.defaults.private_keys = Some(vec!["/keys/default".into(), "/keys/id".into()]);
    let slots = secret_slots(&document);
    assert!(slots.contains(&("p".to_string(), SecretKind::Password)));
    assert!(slots.contains(&("c".to_string(), SecretKind::OneKeyPassword)));
    assert!(slots.contains(&passphrase_slot("/keys/default")));
    assert_eq!(
        slots
            .iter()
            .filter(|slot| **slot == passphrase_slot("/keys/id"))
            .count(),
        1
    );
}

/// A document whose profile names a key under the home directory, and the slot the dialog
/// saves the key's passphrase in, by the path ssh names.
fn document_with_a_key_under_home() -> (ProfilesDocument, SecretSlot) {
    let mut document = document();
    document.profiles[0].settings.private_keys = Some(vec!["~/.ssh/id".into()]);
    let path = dirs::home_dir().expect("a home directory").join(".ssh/id");
    (document, passphrase_slot(&path.to_string_lossy()))
}

#[test]
fn the_slots_cover_a_key_under_the_home_directory() {
    let (document, slot) = document_with_a_key_under_home();
    assert!(secret_slots(&document).contains(&slot));
}

#[test]
fn the_passphrase_of_a_key_under_the_home_directory_reaches_another_machine() {
    let directory = tempfile::tempdir().unwrap();
    let (document, (key, kind)) = document_with_a_key_under_home();
    let here = machine(&directory, "here.toml");
    save_profiles(&here.path, &document).unwrap();
    here.store.set(&key, kind, "key-words").unwrap();
    let data = here.collect_data("token").unwrap();

    let there = machine(&directory, "there.toml");
    there.apply_data("token", &data).unwrap();
    assert_eq!(secret(&there, &key, kind).as_deref(), Some("key-words"));
}

#[test]
fn a_passphrase_from_a_machine_with_another_home_directory_leaves_the_one_here() {
    let directory = tempfile::tempdir().unwrap();
    let (document, (key, kind)) = document_with_a_key_under_home();
    let (elsewhere, _) = passphrase_slot("/another/home/.ssh/id");
    let data = serde_json::json!({
        "document": document,
        "secrets": [{
            "owner": elsewhere,
            "kind": kind_name(kind),
            "value": crypto::encrypt("token", "theirs").unwrap(),
        }],
    });

    let here = machine(&directory, "here.toml");
    save_profiles(&here.path, &document).unwrap();
    here.store.set(&key, kind, "ours").unwrap();
    here.apply_data("token", &data).unwrap();
    assert_eq!(secret(&here, &key, kind).as_deref(), Some("ours"));
    // Nothing here would read it, or remove it later.
    assert_eq!(secret(&here, &elsewhere, kind), None);

    // A key the downloaded profiles no longer name goes with its passphrase.
    let mut without = document;
    without.profiles[0].settings.private_keys = None;
    let data = serde_json::json!({ "document": without });
    here.apply_data("token", &data).unwrap();
    assert_eq!(here.store.count(), 0);
}

#[test]
fn a_passphrase_under_an_id_is_neither_uploaded_nor_stored() {
    let directory = tempfile::tempdir().unwrap();
    let here = machine(&directory, "here");
    save_profiles(&here.path, &document()).unwrap();
    for id in ["p", "c"] {
        here.store.set(id, SecretKind::Passphrase, "old").unwrap();
    }
    let mut data = here.collect_data("token").unwrap();
    assert_eq!(data["secrets"], serde_json::json!([]));

    // An earlier version uploads them.
    data["secrets"] = ["p", "c"]
        .map(|id| {
            serde_json::json!({
                "owner": id,
                "kind": kind_name(SecretKind::Passphrase),
                "value": crypto::encrypt("token", "old").unwrap(),
            })
        })
        .to_vec()
        .into();
    let there = machine(&directory, "there");
    there.apply_data("token", &data).unwrap();
    assert_eq!(there.store.count(), 0);

    // A profile that goes with the download takes its own along.
    data["document"] = serde_json::to_value(ProfilesDocument::default()).unwrap();
    here.apply_data("token", &data).unwrap();
    assert_eq!(here.store.count(), 0);
}

#[test]
fn deleting_a_profiles_secrets_leaves_those_it_shares_with_others() {
    let store = InMemorySecretStore::default();
    for kind in [
        SecretKind::Password,
        SecretKind::RootPassword,
        SecretKind::Passphrase,
    ] {
        store.set("p", kind, "secret").unwrap();
    }
    store.set("other", SecretKind::Password, "kept").unwrap();
    store.set("c", SecretKind::OneKeyPassword, "kept").unwrap();
    let (key, kind) = passphrase_slot("/keys/id");
    store.set(&key, kind, "kept").unwrap();

    delete_profile_secrets(&store, "p").unwrap();
    assert_eq!(store.count(), 3);
    for kind in [
        SecretKind::Password,
        SecretKind::RootPassword,
        SecretKind::Passphrase,
    ] {
        assert!(store.get("p", kind).unwrap().is_none());
    }
}

fn memory_path(
    provider: &ProfilesSyncProvider<InMemorySecretStore>,
    owner: &MemoryOwner,
) -> PathBuf {
    ProfileStore::open(&provider.path)
        .0
        .memory_path_of(owner)
        .unwrap()
}

#[test]
fn the_memories_reach_another_machine_encrypted() {
    let directory = tempfile::tempdir().unwrap();
    let profile = MemoryOwner::Profile("p".into());
    let alias = MemoryOwner::OpenSsh("bastion".into());
    let here = machine(&directory, "here");
    save_profiles(&here.path, &document()).unwrap();
    std::fs::write(memory_path(&here, &profile), "- the disk is small\n").unwrap();
    let alias_file = memory_path(&here, &alias);
    std::fs::create_dir_all(alias_file.parent().unwrap()).unwrap();
    std::fs::write(&alias_file, "- jump host\n").unwrap();

    let data = here.collect_data("token").unwrap();
    assert!(!data.to_string().contains("the disk is small"));
    assert!(!data.to_string().contains("jump host"));

    // There the profile has another name, so another directory, and a memory of its own.
    let there = machine(&directory, "there");
    let mut renamed = document();
    renamed.profiles[0].name = "frontend".into();
    save_profiles(&there.path, &renamed).unwrap();
    std::fs::write(memory_path(&there, &profile), "stale").unwrap();
    there.apply_data("token", &data).unwrap();
    assert_eq!(
        std::fs::read_to_string(memory_path(&there, &profile)).unwrap(),
        "- the disk is small\n"
    );
    assert_eq!(
        std::fs::read_to_string(memory_path(&there, &alias)).unwrap(),
        "- jump host\n"
    );
    assert!(
        memory_path(&there, &profile)
            .parent()
            .unwrap()
            .ends_with("web")
    );
}

#[test]
fn a_memory_emptied_on_one_machine_is_removed_on_the_other() {
    let directory = tempfile::tempdir().unwrap();
    let profile = MemoryOwner::Profile("p".into());
    let alias = MemoryOwner::OpenSsh("bastion".into());
    let here = machine(&directory, "here");
    save_profiles(&here.path, &document()).unwrap();
    std::fs::write(memory_path(&here, &profile), "  \n").unwrap();
    let data = here.collect_data("token").unwrap();

    let there = machine(&directory, "there");
    save_profiles(&there.path, &document()).unwrap();
    std::fs::write(memory_path(&there, &profile), "stale").unwrap();
    let alias_file = memory_path(&there, &alias);
    std::fs::create_dir_all(alias_file.parent().unwrap()).unwrap();
    std::fs::write(&alias_file, "stale").unwrap();
    there.apply_data("token", &data).unwrap();
    assert!(!memory_path(&there, &profile).exists());
    assert!(!alias_file.parent().unwrap().exists());
}

#[test]
fn an_upload_that_knew_no_memories_leaves_them_alone() {
    let directory = tempfile::tempdir().unwrap();
    let profile = MemoryOwner::Profile("p".into());
    let here = machine(&directory, "here");
    save_profiles(&here.path, &document()).unwrap();
    let mut data = here.collect_data("token").unwrap();
    data.as_object_mut().unwrap().remove("memories").unwrap();

    let there = machine(&directory, "there");
    save_profiles(&there.path, &document()).unwrap();
    std::fs::write(memory_path(&there, &profile), "kept").unwrap();
    there.apply_data("token", &data).unwrap();
    assert_eq!(
        std::fs::read_to_string(memory_path(&there, &profile)).unwrap(),
        "kept"
    );
}

#[test]
fn a_memory_that_cannot_be_decrypted_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let profile = MemoryOwner::Profile("p".into());
    let here = machine(&directory, "here");
    save_profiles(&here.path, &document()).unwrap();
    std::fs::write(memory_path(&here, &profile), "- note\n").unwrap();
    let data = here.collect_data("token").unwrap();

    let there = machine(&directory, "there");
    assert!(there.apply_data("other", &data).is_err());
    assert!(!there.path.exists());
}

#[test]
fn nothing_is_uploaded_until_the_profiles_of_an_earlier_version_are_converted() {
    let directory = tempfile::tempdir().unwrap();
    let here = machine(&directory, "here").with_not_converted(Some("line 3".into()));
    let error = here.collect_data("token").unwrap_err();
    assert!(error.to_string().contains("line 3"), "{error}");
    // A download puts the synced profiles in place, and they are uploaded again.
    let there = machine(&directory, "there");
    save_profiles(&there.path, &document()).unwrap();
    let data = there.collect_data("token").unwrap();
    here.apply_data("token", &data).unwrap();
    assert!(here.collect_data("token").is_ok());
}

#[test]
fn the_fingerprint_tells_a_change_and_is_the_same_on_the_machine_that_downloads() {
    let directory = tempfile::tempdir().unwrap();
    let here = machine(&directory, "here");
    let print = |machine: &ProfilesSyncProvider<_>| machine.fingerprint("token").unwrap();
    assert_eq!(print(&here), None);

    save_profiles(&here.path, &document()).unwrap();
    here.store.set("p", SecretKind::Password, "pw").unwrap();
    let first = print(&here);
    assert!(first.is_some());
    assert_eq!(print(&here), first);
    assert_ne!(here.fingerprint("another token").unwrap(), first);

    let there = machine(&directory, "there");
    let data = here.collect_data("token").unwrap();
    there.apply_data("token", &data).unwrap();
    assert_eq!(print(&there), first);

    here.store.set("p", SecretKind::Password, "new").unwrap();
    let with_new_password = print(&here);
    assert_ne!(with_new_password, first);
    let mut changed = document();
    changed.profiles[0].settings.host = Some("other.lan".into());
    save_profiles(&here.path, &changed).unwrap();
    assert_ne!(print(&here), with_new_password);
}
