// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

pub use cloud_object_models::{CloudFolder, CloudFolderModel};

// Re-exported from warp_server_client.
use super::items::folder::WarpDriveFolder;
use super::items::WarpDriveItem;
use super::ObjectTypeAndId;
use crate::appearance::Appearance;
use crate::cloud_object::{CloudModelType, GenericCloudObject, ObjectType, SerializedModel, Space};
use crate::persistence::ModelEvent;
pub use crate::server::ids::FolderId;
use crate::server::ids::SyncId;

/// `FolderObject` is an object-store backed folder.
pub type FolderObject = CloudFolder;
pub type FolderObjectModel = CloudFolderModel;

impl CloudModelType for FolderObjectModel {
    type CloudObjectType = FolderObject;
    type IdType = FolderId;

    fn model_type_name(&self) -> &'static str {
        "Folder"
    }

    fn object_type(&self) -> ObjectType {
        ObjectType::Folder
    }

    fn object_type_and_id(&self, id: SyncId) -> ObjectTypeAndId {
        ObjectTypeAndId::Folder(id)
    }

    fn display_name(&self) -> String {
        self.name.clone()
    }

    fn upsert_event(&self, folder: &FolderObject) -> ModelEvent {
        ModelEvent::UpsertFolder {
            folder: folder.clone(),
        }
    }

    fn bulk_upsert_event(objects: &[FolderObject]) -> ModelEvent {
        ModelEvent::UpsertFolders(objects.to_vec())
    }

    fn should_update_after_server_conflict(&self) -> bool {
        false
    }

    fn serialized(&self) -> SerializedModel {
        SerializedModel::new(self.name.to_owned())
    }

    fn can_move_to_space(&self, current_space: Space, new_space: Space) -> bool {
        // We don't currently support moving folders across spaces.
        current_space == new_space
    }

    fn supports_linking(&self) -> bool {
        true
    }

    fn renders_in_warp_drive(&self) -> bool {
        true
    }

    fn to_warp_drive_item(
        &self,
        id: SyncId,
        _appearance: &Appearance,
        folder: &FolderObject,
    ) -> Option<Box<dyn WarpDriveItem>> {
        Some(Box::new(WarpDriveFolder::new(
            self.object_type_and_id(id),
            folder.clone(),
        )))
    }
}
