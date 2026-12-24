// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::profiles::passphrase_slot;
use crate::secrets::test_support::InMemorySecretStore;

fn found(passphrase: &str) -> Result<Option<Zeroizing<String>>, SshSecretStoreError> {
    Ok(Some(Zeroizing::new(passphrase.to_owned())))
}

fn kept(store: &InMemorySecretStore, path: &str) -> Option<String> {
    let (id, kind) = passphrase_slot(path);
    store
        .get(&id, kind)
        .unwrap()
        .map(|secret| secret.to_string())
}

#[test]
fn an_imported_passphrase_is_kept_for_its_key_unless_there_is_one() {
    let store = InMemorySecretStore::default();
    assert!(!import_passphrase(&store, "/keys/id", || Ok(None)).unwrap());
    assert!(!import_passphrase(&store, "/keys/id", || found("")).unwrap());
    assert!(!import_passphrase(&store, "", || panic!("there is no key")).unwrap());
    assert_eq!(store.count(), 0);

    assert!(import_passphrase(&store, "/keys/id", || found("first")).unwrap());
    assert!(import_passphrase(&store, "/keys/id", || panic!("there is one")).unwrap());
    assert_eq!(kept(&store, "/keys/id").as_deref(), Some("first"));
    assert_eq!(store.count(), 1);
}

#[test]
fn an_imported_passphrase_is_kept_under_the_path_ssh_asks_with() {
    let store = InMemorySecretStore::default();
    let home = dirs::home_dir().unwrap();
    assert!(import_passphrase(&store, "~/.ssh/id", || found("words")).unwrap());
    let asked = home.join(".ssh/id").to_string_lossy().into_owned();
    assert_eq!(kept(&store, &asked).as_deref(), Some("words"));
}

#[test]
fn the_old_slots_are_those_of_ids_alone() {
    let (key, _) = passphrase_slot("/keys/id");
    assert_eq!(
        old_passphrase_slots(["p", "", key.as_str(), "c"]),
        [
            ("p".to_owned(), SecretKind::Passphrase),
            ("c".to_owned(), SecretKind::Passphrase),
        ]
    );
}
