// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::super::memory::MemoryStore;
use super::*;

const ITER: u32 = 1_000;

#[tokio::test]
async fn round_trip_and_ciphertext_only() {
    let store = EncryptedStore::open_with_iterations(MemoryStore::new(), "correct horse", ITER)
        .await
        .unwrap();
    let v = store
        .put(
            "objects/a",
            b"secret workflow".to_vec(),
            Precondition::Absent,
        )
        .await
        .unwrap();
    let raw = store.inner().get("objects/a").await.unwrap().unwrap();
    assert!(!raw.data.windows(6).any(|w| w == b"secret"));
    assert_eq!(raw.version, v);
    let got = store.get("objects/a").await.unwrap().unwrap();
    assert_eq!(got.data, b"secret workflow");
    let keys: Vec<_> = store
        .list("")
        .await
        .unwrap()
        .into_iter()
        .map(|l| l.key)
        .collect();
    assert_eq!(keys, ["objects/a"]);
}

/// The second device reads the first one's salt and gets the same key; a wrong passphrase is refused up front.
#[tokio::test]
async fn second_device_and_wrong_passphrase() {
    let first = EncryptedStore::open_with_iterations(MemoryStore::new(), "pw", ITER)
        .await
        .unwrap();
    first
        .put("k", b"v".to_vec(), Precondition::Any)
        .await
        .unwrap();
    let shared = first.inner;
    let wrong = EncryptedStore::open_with_iterations(shared, "nope", ITER).await;
    let Err(StoreError::Decrypt(_)) = wrong else {
        panic!("a wrong passphrase must be refused");
    };
}

#[tokio::test]
async fn same_key_on_second_open() {
    let first = EncryptedStore::open_with_iterations(MemoryStore::new(), "pw", ITER)
        .await
        .unwrap();
    first
        .put("k", b"v".to_vec(), Precondition::Any)
        .await
        .unwrap();
    // The iteration count given to a later open is ignored: the stored one is used.
    let second = EncryptedStore::open_with_iterations(first.inner, "pw", 7)
        .await
        .unwrap();
    assert_eq!(second.get("k").await.unwrap().unwrap().data, b"v");
}

/// A value copied to another key does not decrypt there: the key is bound in as associated data.
#[tokio::test]
async fn value_bound_to_its_key() {
    let store = EncryptedStore::open_with_iterations(MemoryStore::new(), "pw", ITER)
        .await
        .unwrap();
    store
        .put("a", b"v".to_vec(), Precondition::Any)
        .await
        .unwrap();
    let raw = store.inner().get("a").await.unwrap().unwrap();
    store
        .inner()
        .put("b", raw.data, Precondition::Any)
        .await
        .unwrap();
    assert!(matches!(store.get("b").await, Err(StoreError::Decrypt(_))));
}
