// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::store::encrypted::EncryptedStore;
use crate::store::memory::MemoryStore;
use crate::store::webdav::{WebDavConfig, WebDavStore};
use crate::store::{HttpClient, Listed, Versioned};
use crate::sync_engine::{SyncDataProvider, SyncEngine};
use crate::types::{SyncEngineError, SyncResult, SyncVersionStore};

const PLATFORM: SyncPlatform = SyncPlatform::DriveStorage;
const PASSPHRASE: &str = "correct horse";

/// One storage that several devices open.
#[derive(Clone, Default)]
struct Shared(Arc<MemoryStore>);

impl BlobStore for Shared {
    async fn get(&self, key: &str) -> Result<Option<Versioned>, StoreError> {
        self.0.get(key).await
    }
    async fn put(
        &self,
        key: &str,
        data: Vec<u8>,
        precondition: Precondition,
    ) -> Result<Version, StoreError> {
        self.0.put(key, data, precondition).await
    }
    async fn delete(&self, key: &str, precondition: Precondition) -> Result<(), StoreError> {
        self.0.delete(key, precondition).await
    }
    async fn list(&self, prefix: &str) -> Result<Vec<Listed>, StoreError> {
        self.0.list(prefix).await
    }
}

/// A device: its hosts and the version they are at.
struct Device {
    hosts: Mutex<serde_json::Value>,
    version: Mutex<i64>,
    synced: Mutex<Option<String>>,
}

impl Device {
    /// A device that never synced.
    fn new(hosts: serde_json::Value) -> Self {
        Self {
            hosts: Mutex::new(hosts),
            version: Mutex::new(0),
            synced: Mutex::new(None),
        }
    }
    fn change(&self, hosts: serde_json::Value) {
        *self.hosts.lock().unwrap() = hosts;
    }
    fn hosts(&self) -> serde_json::Value {
        self.hosts.lock().unwrap().clone()
    }
}

impl SyncDataProvider for Device {
    fn section_key(&self) -> &str {
        "ssh"
    }
    fn collect_data(&self, _token: &str) -> Result<serde_json::Value, SyncEngineError> {
        Ok(self.hosts())
    }
    fn fingerprint(&self, _token: &str) -> Result<Option<String>, SyncEngineError> {
        let hosts = self.hosts();
        Ok((hosts != json!({})).then(|| hosts.to_string()))
    }
    fn apply_data(&self, _token: &str, data: &serde_json::Value) -> Result<(), SyncEngineError> {
        *self.hosts.lock().unwrap() = data.clone();
        Ok(())
    }
}

impl SyncVersionStore for Device {
    fn get_sync_version(&self) -> Result<i64, SyncEngineError> {
        Ok(*self.version.lock().unwrap())
    }
    fn set_sync_version(&self, version: i64) -> Result<(), SyncEngineError> {
        *self.version.lock().unwrap() = version;
        Ok(())
    }
    fn update_sync_meta(&self, _time: &str, platform: &str) -> Result<(), SyncEngineError> {
        assert_eq!(platform, "drive_storage");
        Ok(())
    }
    fn get_synced_fingerprint(&self) -> Result<Option<String>, SyncEngineError> {
        Ok(self.synced.lock().unwrap().clone())
    }
    fn set_synced_fingerprint(&self, fingerprint: &str) -> Result<(), SyncEngineError> {
        *self.synced.lock().unwrap() = Some(fingerprint.to_string());
        Ok(())
    }
}

type Encrypted<S> = SyncClient<EncryptedStore<S>>;

async fn engine<S: BlobStore>(storage: S) -> SyncEngine<Encrypted<S>> {
    let store = EncryptedStore::open_with_iterations(storage, PASSPHRASE, 10)
        .await
        .unwrap();
    SyncEngine::with_client(SyncClient::Store(StoreDocument::new(store)))
}

async fn upload<S: BlobStore>(engine: &SyncEngine<Encrypted<S>>, device: &Device) -> SyncResult {
    engine
        .upload(PLATFORM, PASSPHRASE, &[device], device)
        .await
        .unwrap()
}

/// What the automatic sync does at startup.
async fn receive<S: BlobStore>(engine: &SyncEngine<Encrypted<S>>, device: &Device) -> SyncResult {
    engine
        .download_unless_changed(PLATFORM, PASSPHRASE, &[device], device)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_device_gets_the_profiles_another_one_uploaded() {
    let engine = engine(Shared::default()).await;
    let first = Device::new(json!({ "host": "web.internal" }));
    let result = upload(&engine, &first).await;
    assert!(matches!(result, SyncResult::Success { version: 1, .. }));

    let second = Device::new(json!({}));
    let result = receive(&engine, &second).await;
    assert!(matches!(result, SyncResult::Success { version: 1, .. }));
    assert_eq!(second.hosts(), first.hosts());
}

#[tokio::test(flavor = "multi_thread")]
async fn every_change_is_a_new_version_and_no_change_is_none() {
    let engine = engine(Shared::default()).await;
    let first = Device::new(json!({ "host": "a" }));
    let second = Device::new(json!({}));
    upload(&engine, &first).await;
    receive(&engine, &second).await;

    for unchanged in [&first, &second] {
        let result = upload(&engine, unchanged).await;
        assert!(matches!(result, SyncResult::AlreadyUpToDate { version: 1 }));
    }

    first.change(json!({ "host": "b" }));
    let result = upload(&engine, &first).await;
    assert!(matches!(result, SyncResult::Success { version: 2, .. }));
    receive(&engine, &second).await;
    assert_eq!(second.hosts(), json!({ "host": "b" }));

    second.change(json!({ "host": "c" }));
    let result = upload(&engine, &second).await;
    assert!(matches!(result, SyncResult::Success { version: 3, .. }));
    receive(&engine, &first).await;
    assert_eq!(first.hosts(), json!({ "host": "c" }));
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_on_two_devices_are_a_conflict_and_nothing_is_lost() {
    let engine = engine(Shared::default()).await;
    let first = Device::new(json!({ "host": "a" }));
    let second = Device::new(json!({}));
    upload(&engine, &first).await;
    receive(&engine, &second).await;

    first.change(json!({ "host": "mine" }));
    second.change(json!({ "host": "theirs" }));
    upload(&engine, &first).await;
    for result in [
        upload(&engine, &second).await,
        receive(&engine, &second).await,
    ] {
        assert!(matches!(
            result,
            SyncResult::Conflict {
                local_version: 1,
                remote_version: 2
            }
        ));
    }
    assert_eq!(second.hosts(), json!({ "host": "theirs" }));

    // Asked for, a download replaces the change.
    engine
        .download(PLATFORM, PASSPHRASE, &[&second], &second)
        .await
        .unwrap();
    assert_eq!(second.hosts(), json!({ "host": "mine" }));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_storage_sees_no_host_name() {
    let storage = Shared::default();
    let device = Device::new(json!({ "host": "web.internal" }));
    engine(storage.clone())
        .await
        .upload(PLATFORM, PASSPHRASE, &[&device], &device)
        .await
        .unwrap();
    for listed in storage.list("").await.unwrap() {
        let stored = storage.get(&listed.key).await.unwrap().unwrap();
        assert!(!String::from_utf8_lossy(&stored.data).contains("web.internal"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forced_upload_replaces_what_another_device_uploaded() {
    let engine = engine(Shared::default()).await;
    let first = Device::new(json!({ "host": "a" }));
    let second = Device::new(json!({ "host": "b" }));
    upload(&engine, &first).await;
    let result = upload(&engine, &second).await;
    assert!(matches!(result, SyncResult::Conflict { .. }));

    let result = engine
        .force_upload(PLATFORM, PASSPHRASE, &[&second], &second)
        .await
        .unwrap();
    assert!(matches!(result, SyncResult::Success { version: 2, .. }));
    receive(&engine, &first).await;
    assert_eq!(first.hosts(), json!({ "host": "b" }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_before_any_upload_says_so() {
    let device = Device::new(json!({}));
    let error = engine(Shared::default())
        .await
        .download(PLATFORM, PASSPHRASE, &[&device], &device)
        .await
        .unwrap_err();
    assert!(matches!(error, SyncEngineError::NothingStored), "{error}");
}

#[tokio::test]
async fn a_write_does_not_replace_what_another_device_wrote_since_the_read() {
    let storage = Shared::default();
    let mine = StoreDocument::new(storage.clone());
    let theirs = StoreDocument::new(storage);
    let (token, id) = (String::new(), DOCUMENT_KEY.to_string());
    mine.create_gist(PLATFORM, token.clone(), "1".into())
        .await
        .unwrap();
    assert!(
        theirs
            .find_gist(PLATFORM, token.clone())
            .await
            .unwrap()
            .is_some()
    );
    mine.update_gist(PLATFORM, token.clone(), id.clone(), "2".into())
        .await
        .unwrap();

    let refused = theirs
        .update_gist(PLATFORM, token.clone(), id.clone(), "3".into())
        .await;
    assert!(matches!(refused, Err(GistClientError::Store(_))));
    let content = mine.get_gist_content(PLATFORM, token, id).await.unwrap();
    assert_eq!(content, "2");
}

#[expect(
    clippy::disallowed_methods,
    reason = "a client of tests, for a server on this machine"
)]
fn without_proxy() -> HttpClient {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    Box::new(move || client.clone())
}

/// Run against a WebDAV server with `ZAP_NG_TEST_WEBDAV_URL`, `_USERNAME` and `_PASSWORD` set, on an empty folder.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a WebDAV server"]
async fn profiles_go_through_a_webdav_server() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let var = |name: &str| std::env::var(format!("ZAP_NG_TEST_WEBDAV_{name}")).unwrap();
    let store = || {
        let config = WebDavConfig {
            url: var("URL"),
            username: var("USERNAME"),
            password: var("PASSWORD"),
        };
        WebDavStore::new(config, without_proxy()).unwrap()
    };
    let first = Device::new(json!({ "host": "web.internal" }));
    let uploading = engine(store()).await;
    uploading
        .upload(PLATFORM, PASSPHRASE, &[&first], &first)
        .await
        .unwrap();
    first.change(json!({ "host": "db.internal" }));
    uploading
        .upload(PLATFORM, PASSPHRASE, &[&first], &first)
        .await
        .unwrap();

    let second = Device::new(json!({}));
    engine(store())
        .await
        .download(PLATFORM, PASSPHRASE, &[&second], &second)
        .await
        .unwrap();
    assert_eq!(second.hosts(), first.hosts());
    assert_eq!(second.get_sync_version().unwrap(), 2);
}
