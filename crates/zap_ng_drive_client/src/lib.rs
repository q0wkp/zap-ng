// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! ZapNG's implementation of Warp's [`ObjectClient`]: Warp Drive's objects kept in the user's own storage (S3,
//! WebDAV or a gist, through [`zap_ng_sync::store`]), end-to-end encrypted, in place of Warp's server.
//!
//! Each object is one [`record::Record`]. A write that carries the revision the client last saw is refused when
//! the stored record has moved on, as Warp's server refuses it, and every read-modify-write is a conditional
//! write on the store's version, so two devices editing at once never overwrite each other unseen. Other devices'
//! changes arrive by polling the store's listing ([`ObjectClient::get_warp_drive_updates`]).
//!
//! Warp's sharing (guests, link sharing, teams) needs Warp's server and is not offered: those calls fail.

pub mod record;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use async_channel::Sender;
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use cloud_object_client::*;
use cloud_object_models::*;
use cloud_objects::cloud_object::*;
use cloud_objects::drive::sharing::SharingAccessLevel;
use cloud_objects::ids::{
    ClientId, FolderId, GenericStringObjectId, ServerId, ServerIdAndType, SyncId,
};
use rand::Rng;
use rand::distributions::Alphanumeric;
use sha2::{Digest, Sha256};
use zap_ng_sync::store::{BlobStore, Precondition, StoreError, Version};

use crate::record::{Content, OBJECTS, Record, micros, object_key, uid_of_key};

/// How often another device's changes are looked for.
pub const POLL_INTERVAL: Duration = Duration::from_secs(30);

const UNIQUE: &str = "unique/";

/// [`ObjectClient`] over a [`BlobStore`], normally an encrypted one.
pub struct DriveObjectClient<S: BlobStore + 'static> {
    store: S,
    /// Who edits: the uid this device writes as `creator_uid` and `last_editor_uid`.
    user_uid: String,
    poll_interval: Duration,
}

fn new_uid() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(22)
        .map(char::from)
        .collect()
}

fn unique_key(format: &GenericStringObjectFormat, key: &GenericStringObjectUniqueKey) -> String {
    let per = match key.unique_per {
        UniquePer::User => "user",
    };
    let format = serde_json::to_string(format).unwrap_or_default();
    format!(
        "{UNIQUE}{}.json",
        hex::encode(Sha256::digest(format!("{format}\n{per}\n{}", key.key)))
    )
}

fn store_err(e: StoreError) -> anyhow::Error {
    anyhow!(e)
}

fn boxed(object: ServerCloudObject) -> Result<Box<dyn ServerObject>> {
    Ok(match object {
        ServerCloudObject::Preference(o) => Box::new(o),
        ServerCloudObject::EnvVarCollection(o) => Box::new(o),
        ServerCloudObject::WorkflowEnum(o) => Box::new(o),
        ServerCloudObject::AIFact(o) => Box::new(o),
        ServerCloudObject::MCPServer(o) => Box::new(o),
        ServerCloudObject::AIExecutionProfile(o) => Box::new(o),
        ServerCloudObject::TemplatableMCPServer(o) => Box::new(o),
        other => bail!("{other:?} is not a generic string object"),
    })
}

impl<S: BlobStore + 'static> DriveObjectClient<S> {
    pub fn new(store: S, user_uid: String) -> Self {
        Self {
            store,
            user_uid,
            poll_interval: POLL_INTERVAL,
        }
    }

    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }

    pub fn store(&self) -> &S {
        &self.store
    }

    async fn read(&self, uid: &str) -> Result<Option<(Record, Version)>> {
        match self.store.get(&object_key(uid)).await.map_err(store_err)? {
            Some(v) => Ok(Some((serde_json::from_slice(&v.data)?, v.version))),
            None => Ok(None),
        }
    }

    async fn read_existing(&self, uid: &str) -> Result<(Record, Version)> {
        self.read(uid)
            .await?
            .ok_or_else(|| anyhow!("no object {uid}"))
    }

    async fn write(&self, record: &Record, precondition: Precondition) -> Result<(), StoreError> {
        let data = serde_json::to_vec(record).map_err(|e| StoreError::Other(e.to_string()))?;
        self.store
            .put(&object_key(&record.uid), data, precondition)
            .await
            .map(|_| ())
    }

    /// Every stored record.
    async fn all(&self) -> Result<Vec<Record>> {
        let mut out = Vec::new();
        for listed in self.store.list(OBJECTS).await.map_err(store_err)? {
            let Some(uid) = uid_of_key(&listed.key) else {
                continue;
            };
            if let Some((record, _)) = self.read(uid).await? {
                out.push(record);
            }
        }
        Ok(out)
    }

    /// Applies `change` to the stored record, retrying when another device wrote it in between. `change` returns
    /// false to leave the record as it is.
    async fn modify(
        &self,
        uid: &str,
        mut change: impl FnMut(&mut Record) -> bool,
    ) -> Result<Record> {
        for _ in 0..5 {
            let (mut record, version) = self.read_existing(uid).await?;
            if !change(&mut record) {
                return Ok(record);
            }
            match self.write(&record, Precondition::Matches(version)).await {
                Ok(()) => return Ok(record),
                Err(StoreError::Conflict) => continue,
                Err(e) => return Err(store_err(e)),
            }
        }
        bail!("object {uid} kept changing while it was written")
    }

    fn new_record(&self, content: Content, owner: Owner, folder_id: Option<FolderId>) -> Record {
        let now = micros(Utc::now());
        Record {
            uid: new_uid(),
            content,
            owner,
            folder_id: folder_id.map(|f| f.to_string()),
            revision: now,
            metadata_ts: now,
            permissions_ts: now,
            trashed_ts: None,
            creator_uid: Some(self.user_uid.clone()),
            last_editor_uid: Some(self.user_uid.clone()),
            current_editor_uid: None,
        }
    }

    fn created(&self, client_id: ClientId, record: &Record) -> Result<CreatedCloudObject> {
        Ok(CreatedCloudObject {
            client_id,
            revision_and_editor: record.revision_and_editor()?,
            metadata_ts: record.metadata()?.metadata_last_updated_ts,
            server_id_and_type: ServerIdAndType {
                id: record.server_id(),
                id_type: record.object_id_type(),
            },
            creator_uid: record.creator_uid.clone(),
            permissions: record.permissions()?,
        })
    }

    /// Stores a new record; with a uniqueness key, first claims the key, and gives `None` when another object
    /// holds it.
    async fn create(
        &self,
        client_id: ClientId,
        record: Record,
        unique: Option<String>,
    ) -> Result<Option<CreatedCloudObject>> {
        if let Some(key) = &unique {
            match self
                .store
                .put(key, record.uid.clone().into_bytes(), Precondition::Absent)
                .await
            {
                Ok(_) => {}
                Err(StoreError::Conflict) => {
                    // A claim whose object is gone (deleted, or a crash between the two writes) is taken over.
                    let holder = self.store.get(key).await.map_err(store_err)?;
                    let alive = match &holder {
                        Some(v) => self
                            .read(&String::from_utf8_lossy(&v.data))
                            .await?
                            .is_some(),
                        None => false,
                    };
                    if alive {
                        return Ok(None);
                    }
                    let precondition = match holder {
                        Some(v) => Precondition::Matches(v.version),
                        None => Precondition::Absent,
                    };
                    match self
                        .store
                        .put(key, record.uid.clone().into_bytes(), precondition)
                        .await
                    {
                        Ok(_) => {}
                        Err(StoreError::Conflict) => return Ok(None),
                        Err(e) => return Err(store_err(e)),
                    }
                }
                Err(e) => return Err(store_err(e)),
            }
        }
        self.write(&record, Precondition::Absent)
            .await
            .map_err(store_err)?;
        Ok(Some(self.created(client_id, &record)?))
    }

    async fn create_simple(
        &self,
        request: CreateObjectRequest,
        content: Content,
    ) -> Result<CreateCloudObjectResult> {
        let record = self.new_record(content, request.owner, request.initial_folder_id);
        let created = self
            .create(request.client_id, record, None)
            .await?
            .ok_or_else(|| anyhow!("object created twice"))?;
        Ok(CreateCloudObjectResult::Success {
            created_cloud_object: created,
        })
    }

    /// Updates content under Warp's revision rule: with `revision`, only when the stored one is still it.
    async fn update_content(
        &self,
        uid: &str,
        revision: Option<Revision>,
        mut change: impl FnMut(&mut Content),
    ) -> Result<std::result::Result<RevisionAndLastEditor, Record>> {
        let expected = revision.map(|r| r.timestamp_micros());
        let mut rejected = None;
        let editor = self.user_uid.clone();
        let record = self
            .modify(uid, |record| {
                if expected.is_some_and(|e| e != record.revision) {
                    rejected = Some(record.clone());
                    return false;
                }
                rejected = None;
                change(&mut record.content);
                // Revisions must grow even when two writes fall in the same microsecond.
                record.revision = micros(Utc::now()).max(record.revision + 1);
                record.last_editor_uid = Some(editor.clone());
                true
            })
            .await?;
        match rejected {
            Some(stored) => Ok(Err(stored)),
            None => Ok(Ok(record.revision_and_editor()?)),
        }
    }

    /// The uids of `root` and of everything inside it, when it is a folder.
    async fn with_descendants(&self, root: &str) -> Result<Vec<Record>> {
        let all = self.all().await?;
        let mut inside: HashSet<String> = HashSet::from([root.to_string()]);
        loop {
            let before = inside.len();
            for r in &all {
                if r.folder_id.as_ref().is_some_and(|f| inside.contains(f)) {
                    inside.insert(r.uid.clone());
                }
            }
            if inside.len() == before {
                break;
            }
        }
        Ok(all
            .into_iter()
            .filter(|r| inside.contains(&r.uid))
            .collect())
    }

    async fn delete_records(&self, records: Vec<Record>) -> Result<ObjectDeleteResult> {
        let mut deleted_ids = Vec::new();
        for record in records {
            if let Content::GenericString {
                unique_key: Some(key),
                ..
            } = &record.content
            {
                self.store
                    .delete(key, Precondition::Any)
                    .await
                    .map_err(store_err)?;
            }
            self.store
                .delete(&object_key(&record.uid), Precondition::Any)
                .await
                .map_err(store_err)?;
            deleted_ids.push(SyncId::ServerId(record.server_id()));
        }
        Ok(ObjectDeleteResult::Success { deleted_ids })
    }

    fn server_object<T>(
        record: &Record,
        pick: impl FnOnce(ServerCloudObject) -> Option<T>,
    ) -> Result<T> {
        pick(record.to_server_object()?)
            .ok_or_else(|| anyhow!("object {} has another type", record.uid))
    }
}

/// Whether the client's copy, as `known` describes it, is behind the record.
fn is_stale(record: &Record, known: Option<&UpdatedObjectInput>) -> bool {
    let Some(known) = known else { return true };
    let micros_of = |t: &cloud_objects::server_time::ServerTimestamp| t.timestamp_micros();
    known
        .revision_ts
        .as_ref()
        .is_none_or(|t| micros_of(t) != record.revision)
        || known
            .metadata_ts
            .as_ref()
            .is_none_or(|t| micros_of(t) != record.metadata_ts)
        || known
            .permissions_ts
            .as_ref()
            .is_none_or(|t| micros_of(t) != record.permissions_ts)
}

#[async_trait]
impl<S: BlobStore + 'static> ObjectClient for DriveObjectClient<S> {
    async fn create_workflow(
        &self,
        request: CreateObjectRequest,
    ) -> Result<CreateCloudObjectResult> {
        let data = request
            .serialized_model
            .as_ref()
            .ok_or_else(|| anyhow!("missing serialized model for workflow"))?
            .model_as_str()
            .to_owned();
        self.create_simple(request, Content::Workflow { data })
            .await
    }

    async fn update_workflow(
        &self,
        workflow_id: WorkflowId,
        data: SerializedModel,
        revision: Option<Revision>,
    ) -> Result<UpdateCloudObjectResult<ServerWorkflow>> {
        let new = data.take();
        Ok(
            match self
                .update_content(&workflow_id.to_string(), revision, |c| {
                    if let Content::Workflow { data } = c {
                        *data = new.clone();
                    }
                })
                .await?
            {
                Ok(revision_and_editor) => UpdateCloudObjectResult::Success {
                    revision_and_editor,
                },
                Err(stored) => UpdateCloudObjectResult::Rejected {
                    object: Self::server_object(&stored, |o| match o {
                        ServerCloudObject::Workflow(w) => Some(*w),
                        _ => None,
                    })?,
                },
            },
        )
    }

    async fn bulk_create_generic_string_objects(
        &self,
        owner: Owner,
        objects: &[BulkCreateGenericStringObjectsRequest],
    ) -> Result<BulkCreateCloudObjectResult> {
        let mut created = Vec::new();
        let mut records = Vec::new();
        for object in objects {
            let unique = object
                .uniqueness_key
                .as_ref()
                .map(|k| unique_key(&object.format, k));
            let record = self.new_record(
                Content::GenericString {
                    format: object.format,
                    unique_key: unique.clone(),
                    serialized_model: object.serialized_model.model_as_str().to_owned(),
                },
                owner,
                object.initial_folder_id,
            );
            match self.create(object.id, record.clone(), unique).await? {
                Some(c) => {
                    created.push(c);
                    records.push(record);
                }
                None => {
                    // All or nothing, as Warp's server does it.
                    self.delete_records(records).await?;
                    return Ok(BulkCreateCloudObjectResult::GenericStringObjectUniqueKeyConflict);
                }
            }
        }
        Ok(BulkCreateCloudObjectResult::Success {
            created_cloud_objects: created,
        })
    }

    async fn create_generic_string_object(
        &self,
        format: GenericStringObjectFormat,
        uniqueness_key: Option<GenericStringObjectUniqueKey>,
        request: CreateObjectRequest,
    ) -> Result<CreateCloudObjectResult> {
        let unique = uniqueness_key.as_ref().map(|k| unique_key(&format, k));
        let serialized_model = request
            .serialized_model
            .as_ref()
            .ok_or_else(|| anyhow!("missing serialized model"))?
            .model_as_str()
            .to_owned();
        let record = self.new_record(
            Content::GenericString {
                format,
                unique_key: unique.clone(),
                serialized_model,
            },
            request.owner,
            request.initial_folder_id,
        );
        Ok(
            match self.create(request.client_id, record, unique).await? {
                Some(created_cloud_object) => CreateCloudObjectResult::Success {
                    created_cloud_object,
                },
                None => CreateCloudObjectResult::GenericStringObjectUniqueKeyConflict,
            },
        )
    }

    async fn create_notebook(
        &self,
        request: CreateObjectRequest,
    ) -> Result<CreateCloudObjectResult> {
        #[derive(serde::Deserialize)]
        struct SerializedNotebook {
            data: String,
            ai_document_id: Option<String>,
        }
        let notebook: SerializedNotebook = serde_json::from_str(
            request
                .serialized_model
                .as_ref()
                .ok_or_else(|| anyhow!("missing serialized model for notebook"))?
                .model_as_str(),
        )?;
        let title = request.title.clone().unwrap_or_default();
        self.create_simple(
            request,
            Content::Notebook {
                title,
                data: notebook.data,
                ai_document_id: notebook.ai_document_id,
            },
        )
        .await
    }

    async fn update_notebook(
        &self,
        notebook_id: NotebookId,
        title: Option<String>,
        data: Option<SerializedModel>,
        revision: Option<Revision>,
    ) -> Result<UpdateCloudObjectResult<ServerNotebook>> {
        let data = data.map(|d| d.take());
        Ok(
            match self
                .update_content(&notebook_id.to_string(), revision, |c| {
                    if let Content::Notebook {
                        title: t, data: d, ..
                    } = c
                    {
                        if let Some(title) = &title {
                            *t = title.clone();
                        }
                        if let Some(data) = &data {
                            *d = data.clone();
                        }
                    }
                })
                .await?
            {
                Ok(revision_and_editor) => UpdateCloudObjectResult::Success {
                    revision_and_editor,
                },
                Err(stored) => UpdateCloudObjectResult::Rejected {
                    object: Self::server_object(&stored, |o| match o {
                        ServerCloudObject::Notebook(n) => Some(n),
                        _ => None,
                    })?,
                },
            },
        )
    }

    async fn create_folder(&self, request: CreateObjectRequest) -> Result<CreateCloudObjectResult> {
        let name = request
            .serialized_model
            .as_ref()
            .map(|m| m.model_as_str().to_owned())
            .or_else(|| request.title.clone())
            .unwrap_or_default();
        self.create_simple(
            request,
            Content::Folder {
                name,
                is_warp_pack: false,
            },
        )
        .await
    }

    async fn update_folder(
        &self,
        folder_id: FolderId,
        name: SerializedModel,
    ) -> Result<UpdateCloudObjectResult<ServerFolder>> {
        let new = name.take();
        match self
            .update_content(&folder_id.to_string(), None, |c| {
                if let Content::Folder { name, .. } = c {
                    *name = new.clone();
                }
            })
            .await?
        {
            Ok(revision_and_editor) => Ok(UpdateCloudObjectResult::Success {
                revision_and_editor,
            }),
            Err(_) => unreachable!("an update without a revision is never rejected"),
        }
    }

    async fn update_generic_string_object(
        &self,
        object_id: GenericStringObjectId,
        model: SerializedModel,
        revision: Option<Revision>,
    ) -> Result<UpdateCloudObjectResult<Box<dyn ServerObject>>> {
        let new = model.take();
        Ok(
            match self
                .update_content(&object_id.to_string(), revision, |c| {
                    if let Content::GenericString {
                        serialized_model, ..
                    } = c
                    {
                        *serialized_model = new.clone();
                    }
                })
                .await?
            {
                Ok(revision_and_editor) => UpdateCloudObjectResult::Success {
                    revision_and_editor,
                },
                Err(stored) => UpdateCloudObjectResult::Rejected {
                    object: boxed(stored.to_server_object()?)?,
                },
            },
        )
    }

    async fn grab_notebook_edit_access(&self, notebook_id: NotebookId) -> Result<ServerMetadata> {
        let editor = self.user_uid.clone();
        self.modify(&notebook_id.to_string(), |r| {
            r.current_editor_uid = Some(editor.clone());
            r.metadata_ts = micros(Utc::now()).max(r.metadata_ts + 1);
            true
        })
        .await?
        .metadata()
    }

    async fn give_up_notebook_edit_access(
        &self,
        notebook_id: NotebookId,
    ) -> Result<ServerMetadata> {
        self.modify(&notebook_id.to_string(), |r| {
            r.current_editor_uid = None;
            r.metadata_ts = micros(Utc::now()).max(r.metadata_ts + 1);
            true
        })
        .await?
        .metadata()
    }

    async fn get_warp_drive_updates(
        &self,
        message_sender: Sender<ObjectUpdateMessage>,
        stream_ready_sender: Sender<()>,
    ) -> Result<()> {
        let mut seen: Option<HashMap<String, Version>> = None;
        loop {
            let listing: HashMap<String, Version> = self
                .store
                .list(OBJECTS)
                .await
                .map_err(store_err)?
                .into_iter()
                .filter_map(|l| uid_of_key(&l.key).map(|uid| (uid.to_string(), l.version)))
                .collect();
            match &seen {
                // The first listing is the state the client loads in full; only later changes are sent.
                None => {
                    let _ = stream_ready_sender.send(()).await;
                }
                Some(before) => {
                    for (uid, version) in &listing {
                        if before.get(uid) == Some(version) {
                            continue;
                        }
                        let Some((record, _)) = self.read(uid).await? else {
                            continue;
                        };
                        let message = ObjectUpdateMessage::ObjectContentChanged {
                            server_object: Box::new(record.to_server_object()?),
                            last_editor: None,
                        };
                        if message_sender.send(message).await.is_err() {
                            return Ok(());
                        }
                    }
                    for uid in before.keys().filter(|uid| !listing.contains_key(*uid)) {
                        let message = ObjectUpdateMessage::ObjectDeleted {
                            object_uid: ServerId::from_string_lossy(uid),
                        };
                        if message_sender.send(message).await.is_err() {
                            return Ok(());
                        }
                    }
                }
            }
            seen = Some(listing);
            if message_sender.is_closed() {
                return Ok(());
            }
            async_io::Timer::after(self.poll_interval).await;
        }
    }

    async fn fetch_changed_objects(
        &self,
        objects_to_update: ObjectsToUpdate,
        force_refresh: bool,
    ) -> Result<InitialLoadResponse> {
        let known: HashMap<String, &UpdatedObjectInput> = objects_to_update
            .notebooks
            .iter()
            .chain(&objects_to_update.workflows)
            .chain(&objects_to_update.folders)
            .chain(&objects_to_update.generic_string_objects)
            .map(|o| (o.uid.to_string(), o))
            .collect();
        let mut response = InitialLoadResponse::default();
        let mut present = HashSet::new();
        for record in self.all().await? {
            present.insert(record.uid.clone());
            if !force_refresh && !is_stale(&record, known.get(&record.uid).copied()) {
                continue;
            }
            let object = match record.to_server_object() {
                Ok(o) => o,
                Err(e) => {
                    log::warn!("skipping stored object {}: {e:#}", record.uid);
                    continue;
                }
            };
            match object {
                ServerCloudObject::Notebook(n) => response.updated_notebooks.push(n),
                ServerCloudObject::Workflow(w) => response.updated_workflows.push(*w),
                ServerCloudObject::Folder(f) => response.updated_folders.push(f),
                other => {
                    let ObjectType::GenericStringObject(format) = record.object_type() else {
                        continue;
                    };
                    response
                        .updated_generic_string_objects
                        .entry(format)
                        .or_default()
                        .push(boxed(other)?);
                }
            }
        }
        let gone = |list: &[UpdatedObjectInput]| -> Vec<String> {
            list.iter()
                .map(|o| o.uid.to_string())
                .filter(|uid| !present.contains(uid))
                .collect()
        };
        response.deleted_notebooks = gone(&objects_to_update.notebooks)
            .into_iter()
            .map(|u| ServerId::from_string_lossy(u).into())
            .collect();
        response.deleted_workflows = gone(&objects_to_update.workflows)
            .into_iter()
            .map(|u| ServerId::from_string_lossy(u).into())
            .collect();
        response.deleted_folders = gone(&objects_to_update.folders)
            .into_iter()
            .map(|u| ServerId::from_string_lossy(u).into())
            .collect();
        response.deleted_generic_string_objects = gone(&objects_to_update.generic_string_objects)
            .into_iter()
            .map(|u| ServerId::from_string_lossy(u).into())
            .collect();
        Ok(response)
    }

    async fn fetch_single_cloud_object(&self, id: ServerId) -> Result<GetCloudObjectResponse> {
        let uid = id.to_string();
        let mut records = self.with_descendants(&uid).await?;
        let index = records
            .iter()
            .position(|r| r.uid == uid)
            .ok_or_else(|| anyhow!("no object {uid}"))?;
        let root = records.remove(index);
        Ok(GetCloudObjectResponse {
            object: root.to_server_object()?,
            descendants: records
                .iter()
                .filter_map(|r| r.to_server_object().ok())
                .collect(),
            action_histories: Vec::new(),
        })
    }

    async fn transfer_notebook_owner(&self, notebook_id: NotebookId, owner: Owner) -> Result<bool> {
        self.set_owner(&notebook_id.to_string(), owner).await
    }

    async fn transfer_workflow_owner(&self, workflow_id: WorkflowId, owner: Owner) -> Result<bool> {
        self.set_owner(&workflow_id.to_string(), owner).await
    }

    async fn transfer_generic_string_object_owner(
        &self,
        workflow_id: GenericStringObjectId,
        owner: Owner,
    ) -> Result<bool> {
        self.set_owner(&workflow_id.to_string(), owner).await
    }

    async fn trash_object(&self, id: ServerId) -> Result<bool> {
        let now = micros(Utc::now());
        self.modify(&id.to_string(), |r| {
            r.trashed_ts = Some(now);
            r.metadata_ts = now.max(r.metadata_ts + 1);
            true
        })
        .await?;
        Ok(true)
    }

    async fn untrash_object(&self, id: ServerId) -> Result<ObjectMetadataUpdateResult> {
        let record = self
            .modify(&id.to_string(), |r| {
                r.trashed_ts = None;
                r.metadata_ts = micros(Utc::now()).max(r.metadata_ts + 1);
                true
            })
            .await?;
        Ok(ObjectMetadataUpdateResult::Success {
            metadata: Box::new(record.metadata()?),
        })
    }

    async fn delete_object(&self, id: ServerId) -> Result<ObjectDeleteResult> {
        let records = self.with_descendants(&id.to_string()).await?;
        self.delete_records(records).await
    }

    async fn empty_trash(&self, owner: Owner) -> Result<ObjectDeleteResult> {
        let mut doomed = Vec::new();
        for record in self.all().await? {
            if record.owner == owner && record.trashed_ts.is_some() {
                doomed.extend(self.with_descendants(&record.uid).await?);
            }
        }
        let mut seen = HashSet::new();
        doomed.retain(|r| seen.insert(r.uid.clone()));
        self.delete_records(doomed).await
    }

    async fn move_object(
        &self,
        id: ServerId,
        folder_id: Option<FolderId>,
        owner: Owner,
        _object_type: ObjectType,
    ) -> Result<bool> {
        let folder = folder_id.map(|f| f.to_string());
        self.modify(&id.to_string(), |r| {
            r.folder_id = folder.clone();
            r.owner = owner;
            r.metadata_ts = micros(Utc::now()).max(r.metadata_ts + 1);
            true
        })
        .await?;
        Ok(true)
    }

    async fn record_object_action(
        &self,
        id: ServerId,
        action_type: ObjectActionType,
        timestamp: DateTime<Utc>,
        data: Option<String>,
    ) -> Result<ObjectActionHistory> {
        // Action histories (how often an object was run) stay on the device: nothing is stored for them.
        let (record, _) = self.read_existing(&id.to_string()).await?;
        let hashed_sqlite_id = ServerIdAndType {
            id: record.server_id(),
            id_type: record.object_id_type(),
        }
        .sqlite_type_and_uid_hash();
        let now = Utc::now();
        Ok(ObjectActionHistory {
            uid: record.uid.clone(),
            hashed_sqlite_id: hashed_sqlite_id.clone(),
            latest_processed_at_timestamp: now,
            actions: vec![ObjectAction {
                action_type,
                uid: record.uid,
                hashed_sqlite_id,
                action_subtype: ObjectActionSubtype::SingleAction {
                    timestamp,
                    processed_at_timestamp: Some(now),
                    data,
                    pending: false,
                },
            }],
        })
    }

    async fn leave_object(&self, _id: ServerId) -> Result<ObjectDeleteResult> {
        Ok(ObjectDeleteResult::Failure)
    }

    async fn set_object_link_permissions(
        &self,
        _object_id: ServerId,
        _access_level: SharingAccessLevel,
    ) -> Result<ObjectPermissionUpdateResult> {
        Ok(ObjectPermissionUpdateResult::Failure)
    }

    async fn remove_object_link_permissions(
        &self,
        _object_id: ServerId,
    ) -> Result<ObjectPermissionUpdateResult> {
        Ok(ObjectPermissionUpdateResult::Failure)
    }

    async fn add_object_guests(
        &self,
        _object_id: ServerId,
        _guest_emails: Vec<String>,
        _access_level: AccessLevel,
    ) -> Result<ObjectPermissionsUpdateData> {
        bail!("sharing needs Warp's server and is not available with ZapNG's own storage")
    }

    async fn update_object_guests(
        &self,
        _object_id: ServerId,
        _guest_emails: Vec<String>,
        _access_level: AccessLevel,
    ) -> Result<ServerPermissions> {
        bail!("sharing needs Warp's server and is not available with ZapNG's own storage")
    }

    async fn remove_object_guest(
        &self,
        _object_id: ServerId,
        _guest: GuestIdentifier,
    ) -> Result<ServerPermissions> {
        bail!("sharing needs Warp's server and is not available with ZapNG's own storage")
    }

    async fn fetch_environment_last_task_run_timestamps(
        &self,
    ) -> Result<HashMap<String, DateTime<Utc>>> {
        Ok(HashMap::new())
    }
}

impl<S: BlobStore + 'static> DriveObjectClient<S> {
    async fn set_owner(&self, uid: &str, owner: Owner) -> Result<bool> {
        self.modify(uid, |r| {
            r.owner = owner;
            r.permissions_ts = micros(Utc::now()).max(r.permissions_ts + 1);
            true
        })
        .await?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
