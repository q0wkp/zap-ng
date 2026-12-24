// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use http_client::proxy::{FollowingClient, ProxyConfig};

use super::memory::MemoryStore;
use super::*;

pub(super) fn following_the_setting() -> HttpClient {
    let client = FollowingClient::new(ProxyConfig::client_builder).expect("a client");
    Box::new(move || client.current())
}

#[allow(
    clippy::disallowed_methods,
    reason = "a client of tests, for a server on this machine"
)]
pub(super) fn without_proxy() -> HttpClient {
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("a client");
    Box::new(move || client.clone())
}

#[test]
fn keys() {
    assert!(is_valid_key("objects/abc-1.json"));
    assert!(is_valid_key("keyinfo.json"));
    for bad in ["", "/a", "a/", "a//b", "a/../b", "./a", "a b", "a~b", "é"] {
        assert!(!is_valid_key(bad), "{bad:?}");
    }
}

/// The contract every backend follows. `root` is a key prefix of the test's own, so that a run leaves other
/// data alone; the keys it writes are deleted again.
pub(super) async fn contract<S: BlobStore>(s: &S, root: &str) {
    let x = format!("{root}/a/x");
    let y = format!("{root}/b/y");
    assert_eq!(s.get(&x).await.unwrap(), None);
    let v1 = s
        .put(&x, b"one".to_vec(), Precondition::Absent)
        .await
        .unwrap();
    assert!(matches!(
        s.put(&x, b"two".to_vec(), Precondition::Absent).await,
        Err(StoreError::Conflict)
    ));
    let v2 = s
        .put(&x, b"two".to_vec(), Precondition::Matches(v1.clone()))
        .await
        .unwrap();
    assert_ne!(v1, v2);
    assert!(matches!(
        s.put(&x, b"three".to_vec(), Precondition::Matches(v1.clone()))
            .await,
        Err(StoreError::Conflict)
    ));
    let got = s.get(&x).await.unwrap().unwrap();
    assert_eq!(got.data, b"two");
    assert_eq!(got.version, v2);
    s.put(&y, b"y".to_vec(), Precondition::Any).await.unwrap();
    let listed = s.list(&format!("{root}/a/")).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].key, x);
    let mut all: Vec<_> = s
        .list(&format!("{root}/"))
        .await
        .unwrap()
        .into_iter()
        .map(|l| l.key)
        .collect();
    all.sort();
    assert_eq!(all, [x.clone(), y.clone()]);
    assert!(matches!(
        s.delete(&x, Precondition::Matches(v1)).await,
        Err(StoreError::Conflict)
    ));
    s.delete(&x, Precondition::Matches(v2)).await.unwrap();
    s.delete(&x, Precondition::Any).await.unwrap();
    s.delete(&y, Precondition::Any).await.unwrap();
    assert_eq!(s.get(&x).await.unwrap(), None);
    assert!(s.list(&format!("{root}/")).await.unwrap().is_empty());
}

#[tokio::test]
async fn memory_store_contract() {
    contract(&MemoryStore::new(), "t").await;
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn run_id() -> String {
    format!("contract-{}", std::process::id())
}

/// Runs the contract against a real S3 service: set ZAP_NG_TEST_S3_ENDPOINT, _REGION, _BUCKET, _ACCESS_KEY_ID,
/// _SECRET_ACCESS_KEY (and _PATH_STYLE=1 for MinIO), then `cargo test -p zap_ng_sync -- --ignored live_`.
#[tokio::test]
#[ignore]
async fn live_s3_contract() {
    let Some(endpoint) = env("ZAP_NG_TEST_S3_ENDPOINT") else {
        panic!("ZAP_NG_TEST_S3_ENDPOINT is not set");
    };
    let store = s3::S3Store::new(
        s3::S3Config {
            endpoint,
            region: env("ZAP_NG_TEST_S3_REGION").unwrap_or_else(|| "us-east-1".into()),
            bucket: env("ZAP_NG_TEST_S3_BUCKET").expect("ZAP_NG_TEST_S3_BUCKET"),
            prefix: "zap-ng-test".into(),
            access_key_id: env("ZAP_NG_TEST_S3_ACCESS_KEY_ID")
                .expect("ZAP_NG_TEST_S3_ACCESS_KEY_ID"),
            secret_access_key: env("ZAP_NG_TEST_S3_SECRET_ACCESS_KEY")
                .expect("ZAP_NG_TEST_S3_SECRET_ACCESS_KEY"),
            path_style: env("ZAP_NG_TEST_S3_PATH_STYLE").is_some_and(|v| v == "1"),
        },
        without_proxy(),
    )
    .unwrap();
    contract(&store, &run_id()).await;
}

/// Runs the contract against a real WebDAV server: set ZAP_NG_TEST_WEBDAV_URL, _USERNAME and _PASSWORD.
#[tokio::test]
#[ignore]
async fn live_webdav_contract() {
    let Some(url) = env("ZAP_NG_TEST_WEBDAV_URL") else {
        panic!("ZAP_NG_TEST_WEBDAV_URL is not set");
    };
    let store = webdav::WebDavStore::new(
        webdav::WebDavConfig {
            url,
            username: env("ZAP_NG_TEST_WEBDAV_USERNAME").unwrap_or_default(),
            password: env("ZAP_NG_TEST_WEBDAV_PASSWORD").unwrap_or_default(),
        },
        without_proxy(),
    )
    .unwrap();
    contract(&store, &run_id()).await;
}
