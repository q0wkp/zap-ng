// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use http_client::proxy::test_util::{assert_follows_the_setting, install_crypto_provider};

use super::super::tests::following_the_setting;
use super::*;

#[test]
fn file_names_round_trip() {
    assert_eq!(file_name("objects/abc.bin"), "objects~abc.bin");
    assert_eq!(key_of("objects~abc.bin"), "objects/abc.bin");
}

#[test]
fn preconditions() {
    let v = Version("a".into());
    assert!(holds(&Precondition::Any, None));
    assert!(holds(&Precondition::Absent, None));
    assert!(!holds(&Precondition::Absent, Some(&v)));
    assert!(holds(&Precondition::Matches(v.clone()), Some(&v)));
    assert!(!holds(
        &Precondition::Matches(Version("b".into())),
        Some(&v)
    ));
    assert!(!holds(&Precondition::Matches(v), None));
}

#[tokio::test]
async fn the_client_follows_the_proxy_setting() {
    install_crypto_provider();
    let store = GistStore::new(SyncPlatform::GitHub, String::new(), following_the_setting());
    assert_follows_the_setting(async |url| {
        let _ = store.request(Method::GET, url).send().await;
    })
    .await;
}
