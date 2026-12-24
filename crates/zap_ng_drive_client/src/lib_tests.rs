// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;

use cloud_objects::auth::user_uid::UserUid;
use zap_ng_sync::store::Listed;
use zap_ng_sync::store::memory::MemoryStore;

use super::*;

/// One store shared by several clients, as several devices share the user's bucket.
#[derive(Clone)]
struct Shared(Arc<MemoryStore>);

impl BlobStore for Shared {
    async fn get(&self, key: &str) -> Result<Option<zap_ng_sync::store::Versioned>, StoreError> {
        self.0.get(key).await
    }
    async fn put(&self, key: &str, data: Vec<u8>, p: Precondition) -> Result<Version, StoreError> {
        self.0.put(key, data, p).await
    }
    async fn delete(&self, key: &str, p: Precondition) -> Result<(), StoreError> {
        self.0.delete(key, p).await
    }
    async fn list(&self, prefix: &str) -> Result<Vec<Listed>, StoreError> {
        self.0.list(prefix).await
    }
}

fn devices() -> (DriveObjectClient<Shared>, DriveObjectClient<Shared>) {
    let store = Shared(Arc::new(MemoryStore::new()));
    (
        DriveObjectClient::new(store.clone(), "device-a".into()),
        DriveObjectClient::new(store, "device-b".into()),
    )
}

fn owner() -> Owner {
    Owner::User {
        user_uid: UserUid::new("local-user"),
    }
}

fn request(
    model: Option<&str>,
    title: Option<&str>,
    folder: Option<FolderId>,
) -> CreateObjectRequest {
    CreateObjectRequest {
        serialized_model: model.map(|m| SerializedModel::new(m.to_string())),
        title: title.map(str::to_string),
        owner: owner(),
        client_id: ClientId::new(),
        initial_folder_id: folder,
        entrypoint: CloudObjectEventEntrypoint::Unknown,
    }
}

fn created(result: CreateCloudObjectResult) -> CreatedCloudObject {
    match result {
        CreateCloudObjectResult::Success {
            created_cloud_object,
        } => created_cloud_object,
        other => panic!("not created: {other:?}"),
    }
}

async fn new_notebook(
    client: &DriveObjectClient<Shared>,
    folder: Option<FolderId>,
) -> CreatedCloudObject {
    created(
        client
            .create_notebook(request(
                Some(r##"{"data":"# hi","ai_document_id":null}"##),
                Some("Notes"),
                folder,
            ))
            .await
            .unwrap(),
    )
}

#[tokio::test]
async fn create_then_fetch_on_another_device() {
    let (a, b) = devices();
    let c = new_notebook(&a, None).await;
    assert_eq!(c.server_id_and_type.id_type, ObjectIdType::Notebook);
    assert_eq!(c.creator_uid.as_deref(), Some("device-a"));

    let loaded = b
        .fetch_changed_objects(ObjectsToUpdate::default(), false)
        .await
        .unwrap();
    assert_eq!(loaded.updated_notebooks.len(), 1);
    let notebook = &loaded.updated_notebooks[0];
    assert_eq!(notebook.model.title, "Notes");
    assert_eq!(notebook.model.data, "# hi");
    assert_eq!(notebook.metadata.uid, c.server_id_and_type.id);
}

#[tokio::test]
async fn stale_revision_is_rejected_with_the_stored_object() {
    let (a, b) = devices();
    let c = new_notebook(&a, None).await;
    let id: NotebookId = c.server_id_and_type.id.into();
    let first = c.revision_and_editor.revision;

    let UpdateCloudObjectResult::Success {
        revision_and_editor,
    } = b
        .update_notebook(
            id,
            None,
            Some(SerializedModel::new("from b".into())),
            Some(first),
        )
        .await
        .unwrap()
    else {
        panic!("b's update from the current revision must pass");
    };
    assert_ne!(revision_and_editor.revision, first);
    assert_eq!(
        revision_and_editor.last_editor_uid.as_deref(),
        Some("device-b")
    );

    // a still holds the first revision: its edit is refused, and it gets b's version back.
    match a
        .update_notebook(
            id,
            None,
            Some(SerializedModel::new("from a".into())),
            Some(first),
        )
        .await
        .unwrap()
    {
        UpdateCloudObjectResult::Rejected { object } => assert_eq!(object.model.data, "from b"),
        UpdateCloudObjectResult::Success { .. } => panic!("a stale update must be rejected"),
    }
}

#[tokio::test]
async fn changed_and_deleted_objects_are_reported() {
    let (a, b) = devices();
    let one = new_notebook(&a, None).await;
    let two = new_notebook(&a, None).await;
    let input = |c: &CreatedCloudObject| UpdatedObjectInput {
        actions_ts: None,
        metadata_ts: Some(c.metadata_ts),
        permissions_ts: Some(c.permissions.permissions_last_updated_ts),
        revision_ts: Some(c.revision_and_editor.revision.into()),
        uid: c.server_id_and_type.id,
    };
    let known = ObjectsToUpdate {
        notebooks: vec![input(&one), input(&two)],
        ..Default::default()
    };
    // Nothing changed yet.
    let r = b.fetch_changed_objects(known.clone(), false).await.unwrap();
    assert!(r.updated_notebooks.is_empty() && r.deleted_notebooks.is_empty());

    b.trash_object(one.server_id_and_type.id).await.unwrap();
    b.delete_object(two.server_id_and_type.id).await.unwrap();
    let r = a.fetch_changed_objects(known, false).await.unwrap();
    assert_eq!(r.updated_notebooks.len(), 1);
    assert!(r.updated_notebooks[0].metadata.trashed_ts.is_some());
    assert_eq!(
        r.deleted_notebooks,
        vec![NotebookId::from(two.server_id_and_type.id)]
    );
}

#[tokio::test]
async fn deleting_a_folder_deletes_what_is_inside() {
    let (a, _) = devices();
    let folder = created(
        a.create_folder(request(Some("Work"), None, None))
            .await
            .unwrap(),
    );
    let folder_id: FolderId = folder.server_id_and_type.id.into();
    let sub = created(
        a.create_folder(request(Some("Sub"), None, Some(folder_id)))
            .await
            .unwrap(),
    );
    new_notebook(&a, Some(sub.server_id_and_type.id.into())).await;
    let outside = new_notebook(&a, None).await;

    let fetched = a
        .fetch_single_cloud_object(folder.server_id_and_type.id)
        .await
        .unwrap();
    assert_eq!(fetched.descendants.len(), 2);

    let ObjectDeleteResult::Success { deleted_ids } =
        a.delete_object(folder.server_id_and_type.id).await.unwrap()
    else {
        panic!("delete failed");
    };
    assert_eq!(deleted_ids.len(), 3);
    let left = a
        .fetch_changed_objects(ObjectsToUpdate::default(), false)
        .await
        .unwrap();
    assert!(left.updated_folders.is_empty());
    assert_eq!(left.updated_notebooks.len(), 1);
    assert_eq!(
        left.updated_notebooks[0].metadata.uid,
        outside.server_id_and_type.id
    );
}

#[tokio::test]
async fn polling_reports_other_devices_changes() {
    let (a, b) = devices();
    let a = Arc::new(a.with_poll_interval(Duration::from_millis(20)));
    let (tx, rx) = async_channel::unbounded();
    let (ready_tx, ready_rx) = async_channel::unbounded();
    let poller = {
        let a = a.clone();
        tokio::spawn(async move { a.get_warp_drive_updates(tx, ready_tx).await })
    };
    ready_rx.recv().await.unwrap();

    let c = new_notebook(&b, None).await;
    match rx.recv().await.unwrap() {
        ObjectUpdateMessage::ObjectContentChanged { server_object, .. } => {
            assert_eq!(server_object.metadata().uid, c.server_id_and_type.id)
        }
        other => panic!("unexpected {other:?}"),
    }
    b.delete_object(c.server_id_and_type.id).await.unwrap();
    match rx.recv().await.unwrap() {
        ObjectUpdateMessage::ObjectDeleted { object_uid } => {
            assert_eq!(object_uid, c.server_id_and_type.id)
        }
        other => panic!("unexpected {other:?}"),
    }
    drop(rx);
    poller.await.unwrap().unwrap();
}

#[tokio::test]
async fn sharing_is_refused() {
    let (a, _) = devices();
    let c = new_notebook(&a, None).await;
    assert!(
        a.add_object_guests(
            c.server_id_and_type.id,
            vec!["x@example.com".into()],
            AccessLevel::Viewer
        )
        .await
        .is_err()
    );
    assert!(matches!(
        a.leave_object(c.server_id_and_type.id).await.unwrap(),
        ObjectDeleteResult::Failure
    ));
}

/// The whole path on a real S3 service: two devices, each opening the bucket with the passphrase, one creating and
/// editing a notebook, the other loading it. Set the ZAP_NG_TEST_S3_* variables that `zap_ng_sync`'s live store
/// test reads, then `cargo test -p zap_ng_drive_client -- --ignored live_`.
#[tokio::test]
#[ignore]
#[allow(clippy::disallowed_methods, reason = "a client of tests")]
async fn live_s3_two_devices() {
    use zap_ng_sync::store::encrypted::EncryptedStore;
    use zap_ng_sync::store::s3::{S3Config, S3Store};
    let env = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n} is not set"));
    let prefix = format!("zap-ng-drive-test-{}", std::process::id());
    let open = |device: &'static str| {
        let config = S3Config {
            endpoint: env("ZAP_NG_TEST_S3_ENDPOINT"),
            region: std::env::var("ZAP_NG_TEST_S3_REGION").unwrap_or_else(|_| "us-east-1".into()),
            bucket: env("ZAP_NG_TEST_S3_BUCKET"),
            prefix: prefix.clone(),
            access_key_id: env("ZAP_NG_TEST_S3_ACCESS_KEY_ID"),
            secret_access_key: env("ZAP_NG_TEST_S3_SECRET_ACCESS_KEY"),
            path_style: std::env::var("ZAP_NG_TEST_S3_PATH_STYLE").is_ok_and(|v| v == "1"),
        };
        async move {
            let store = EncryptedStore::open_with_iterations(
                S3Store::new(config, Box::new(reqwest::Client::new)).unwrap(),
                "test passphrase",
                1_000,
            )
            .await
            .unwrap();
            DriveObjectClient::new(store, device.into())
        }
    };
    let a = open("device-a").await;
    let b = open("device-b").await;
    let c = created(
        a.create_notebook(request(
            Some(r##"{"data":"# from a","ai_document_id":null}"##),
            Some("Live"),
            None,
        ))
        .await
        .unwrap(),
    );
    let id: NotebookId = c.server_id_and_type.id.into();
    let UpdateCloudObjectResult::Success { .. } = b
        .update_notebook(
            id,
            None,
            Some(SerializedModel::new("# edited on b".into())),
            Some(c.revision_and_editor.revision),
        )
        .await
        .unwrap()
    else {
        panic!("b's edit must pass");
    };
    let loaded = a
        .fetch_changed_objects(ObjectsToUpdate::default(), false)
        .await
        .unwrap();
    assert_eq!(loaded.updated_notebooks.len(), 1);
    assert_eq!(loaded.updated_notebooks[0].model.data, "# edited on b");
    // Clean up, including the key info.
    a.delete_object(c.server_id_and_type.id).await.unwrap();
    a.store()
        .inner()
        .delete(zap_ng_sync::store::encrypted::KEY_INFO, Precondition::Any)
        .await
        .unwrap();
}
