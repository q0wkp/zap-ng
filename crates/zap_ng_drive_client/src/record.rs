// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! How one Warp Drive object is stored: a [`Record`] serialized as JSON, encrypted, under `objects/<uid>.json`.
//! The format is ZapNG's own and does not follow Warp's GraphQL schema; [`Record::to_server_object`] builds the
//! same server objects Warp's client builds from a GraphQL answer (`TryFromGql` in `cloud_object_models`).

use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Utc};
use cloud_object_models::*;
use cloud_objects::cloud_object::*;
use cloud_objects::ids::{FolderId, GenericStringObjectId, ServerId, SyncId};
use serde::{Deserialize, Serialize};

pub const OBJECTS: &str = "objects/";

pub fn object_key(uid: &str) -> String {
    format!("{OBJECTS}{uid}.json")
}

pub fn uid_of_key(key: &str) -> Option<&str> {
    key.strip_prefix(OBJECTS)?.strip_suffix(".json")
}

/// What kind of object a record holds, with the fields that kind has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Content {
    Folder {
        name: String,
        is_warp_pack: bool,
    },
    Notebook {
        title: String,
        data: String,
        ai_document_id: Option<String>,
    },
    Workflow {
        /// The workflow as JSON, as Warp's client serializes it.
        data: String,
    },
    GenericString {
        format: GenericStringObjectFormat,
        /// The uniqueness key it was created with, if any: `<unique_per>:<key>`.
        unique_key: Option<String>,
        serialized_model: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub uid: String,
    pub content: Content,
    pub owner: Owner,
    pub folder_id: Option<String>,
    /// Microseconds since the epoch, as Warp's revisions are.
    pub revision: i64,
    pub metadata_ts: i64,
    pub permissions_ts: i64,
    pub trashed_ts: Option<i64>,
    pub creator_uid: Option<String>,
    pub last_editor_uid: Option<String>,
    pub current_editor_uid: Option<String>,
}

pub fn micros(time: DateTime<Utc>) -> i64 {
    time.timestamp_micros()
}

fn ts(micros: i64) -> Result<cloud_objects::server_time::ServerTimestamp> {
    let time = DateTime::<Utc>::from_timestamp_micros(micros)
        .ok_or_else(|| anyhow!("bad time {micros}"))?;
    Ok(time.into())
}

impl Record {
    pub fn object_id_type(&self) -> ObjectIdType {
        match self.content {
            Content::Folder { .. } => ObjectIdType::Folder,
            Content::Notebook { .. } => ObjectIdType::Notebook,
            Content::Workflow { .. } => ObjectIdType::Workflow,
            Content::GenericString { .. } => ObjectIdType::GenericStringObject,
        }
    }

    pub fn object_type(&self) -> ObjectType {
        match &self.content {
            Content::Folder { .. } => ObjectType::Folder,
            Content::Notebook { .. } => ObjectType::Notebook,
            Content::Workflow { .. } => ObjectType::Workflow,
            Content::GenericString { format, .. } => ObjectType::GenericStringObject(*format),
        }
    }

    pub fn server_id(&self) -> ServerId {
        ServerId::from_string_lossy(&self.uid)
    }

    pub fn metadata(&self) -> Result<ServerMetadata> {
        Ok(ServerMetadata {
            uid: self.server_id(),
            revision: Revision::from_unix_timestamp_micros(self.revision)?,
            metadata_last_updated_ts: ts(self.metadata_ts)?,
            trashed_ts: self.trashed_ts.map(ts).transpose()?,
            folder_id: self
                .folder_id
                .as_deref()
                .map(|f| FolderId::from(ServerId::from_string_lossy(f))),
            is_welcome_object: false,
            creator_uid: self.creator_uid.clone(),
            last_editor_uid: self.last_editor_uid.clone(),
            current_editor_uid: self.current_editor_uid.clone(),
        })
    }

    pub fn permissions(&self) -> Result<ServerPermissions> {
        Ok(ServerPermissions {
            space: self.owner,
            guests: Vec::new(),
            anyone_link_sharing: None,
            permissions_last_updated_ts: ts(self.permissions_ts)?,
        })
    }

    pub fn revision_and_editor(&self) -> Result<RevisionAndLastEditor> {
        Ok(RevisionAndLastEditor {
            revision: Revision::from_unix_timestamp_micros(self.revision)?,
            last_editor_uid: self.last_editor_uid.clone(),
        })
    }

    /// The object as Warp's client holds what its server sent.
    pub fn to_server_object(&self) -> Result<ServerCloudObject> {
        let id = SyncId::ServerId(self.server_id());
        let metadata = self.metadata()?;
        let permissions = self.permissions()?;
        Ok(match &self.content {
            Content::Folder { name, is_warp_pack } => ServerCloudObject::Folder(ServerFolder::new(
                id,
                CloudFolderModel::new(name, *is_warp_pack),
                metadata,
                permissions,
            )),
            Content::Notebook {
                title,
                data,
                ai_document_id,
            } => ServerCloudObject::Notebook(ServerNotebook::new(
                id,
                CloudNotebookModel {
                    title: title.clone(),
                    data: data.clone(),
                    ai_document_id: ai_document_id
                        .as_deref()
                        .map(ai::document::AIDocumentId::try_from)
                        .transpose()?,
                    conversation_id: None,
                },
                metadata,
                permissions,
            )),
            Content::Workflow { data } => {
                ServerCloudObject::Workflow(Box::new(ServerWorkflow::new(
                    id,
                    CloudWorkflowModel {
                        data: serde_json::from_str(data).context("stored workflow")?,
                    },
                    metadata,
                    permissions,
                )))
            }
            Content::GenericString {
                format: GenericStringObjectFormat::Json(json_type),
                serialized_model,
                ..
            } => generic_string(*json_type, id, serialized_model, metadata, permissions)?,
        })
    }
}

fn gso<T, S>(
    id: SyncId,
    serialized: &str,
    metadata: ServerMetadata,
    permissions: ServerPermissions,
) -> Result<GenericServerObject<GenericStringObjectId, GenericStringModel<T, S>>>
where
    T: std::fmt::Debug + Clone + Send + Sync + 'static,
    S: Serializer<T>,
{
    Ok(GenericServerObject::new(
        id,
        GenericStringModel::<T, S>::deserialize_owned(serialized)?,
        metadata,
        permissions,
    ))
}

/// The generic string object of each JSON type, as Warp's `server_gso_to_cloud_object` makes it.
fn generic_string(
    json_type: JsonObjectType,
    id: SyncId,
    s: &str,
    m: ServerMetadata,
    p: ServerPermissions,
) -> Result<ServerCloudObject> {
    Ok(match json_type {
        JsonObjectType::Preference => {
            ServerCloudObject::Preference(gso::<Preference, JsonSerializer>(id, s, m, p)?)
        }
        JsonObjectType::EnvVarCollection => {
            ServerCloudObject::EnvVarCollection(gso::<EnvVarCollection, JsonSerializer>(
                id, s, m, p,
            )?)
        }
        JsonObjectType::WorkflowEnum => {
            ServerCloudObject::WorkflowEnum(gso::<WorkflowEnum, JsonSerializer>(id, s, m, p)?)
        }
        JsonObjectType::AIFact => {
            ServerCloudObject::AIFact(gso::<AIFact, JsonSerializer>(id, s, m, p)?)
        }
        JsonObjectType::MCPServer => {
            ServerCloudObject::MCPServer(gso::<MCPServer, JsonSerializer>(id, s, m, p)?)
        }
        JsonObjectType::AIExecutionProfile => {
            ServerCloudObject::AIExecutionProfile(gso::<AIExecutionProfile, JsonSerializer>(
                id, s, m, p,
            )?)
        }
        JsonObjectType::TemplatableMCPServer => {
            ServerCloudObject::TemplatableMCPServer(gso::<TemplatableMCPServer, JsonSerializer>(
                id, s, m, p,
            )?)
        }
    })
}
