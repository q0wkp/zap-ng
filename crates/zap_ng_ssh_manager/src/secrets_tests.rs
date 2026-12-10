// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::test_support::InMemorySecretStore;
use super::*;

#[test]
fn set_get_delete_roundtrip() {
    let store = InMemorySecretStore::default();
    let node = "abc-123";
    store.set(node, SecretKind::Password, "hunter2").unwrap();
    let got = store.get(node, SecretKind::Password).unwrap().unwrap();
    assert_eq!(&*got, "hunter2");
    store.delete(node, SecretKind::Password).unwrap();
    assert!(store.get(node, SecretKind::Password).unwrap().is_none());
}

#[test]
fn password_and_passphrase_have_separate_keys() {
    let store = InMemorySecretStore::default();
    store.set("n", SecretKind::Password, "pw").unwrap();
    store.set("n", SecretKind::Passphrase, "pp").unwrap();
    store
        .set("n", SecretKind::OneKeyPassword, "onekey-pw")
        .unwrap();
    assert_eq!(
        &*store.get("n", SecretKind::Password).unwrap().unwrap(),
        "pw"
    );
    assert_eq!(
        &*store.get("n", SecretKind::Passphrase).unwrap().unwrap(),
        "pp"
    );
    assert_eq!(
        &*store.get("n", SecretKind::OneKeyPassword).unwrap().unwrap(),
        "onekey-pw"
    );
}

#[test]
fn delete_missing_is_idempotent() {
    let store = InMemorySecretStore::default();
    // Should not error on absent key.
    store.delete("never-stored", SecretKind::Password).unwrap();
}
