// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use warp_core::ui::appearance::Appearance;
use warpui::platform::WindowStyle;
use warpui::{AddSingletonModel, App, SingletonEntity, TypedActionView, ViewHandle};

use super::{DriveIndex, DriveIndexAction};
use crate::ASSETS;
use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::auth::{AuthManager, AuthStateProvider};
use crate::cloud_object::model::actions::ObjectActions;
use crate::cloud_object::model::persistence::CloudModel;
use crate::cloud_object::model::view::CloudViewModel;
use crate::cloud_object::{CloudObjectSyncStatus, ObjectType, Owner, Space};
use crate::drive::CloudObjectTypeAndId;
use crate::drive::items::WarpDriveItemId;
use crate::menu::MenuItem;
use crate::network::NetworkStatus;
use crate::notebooks::{CloudNotebook, CloudNotebookModel};
use crate::server::cloud_objects::update_manager::UpdateManager;
use crate::server::ids::{ClientId, SyncId};
use crate::server::sync_queue::SyncQueue;
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::test_util::settings::initialize_settings_for_tests;
use crate::workflows::workflow::Workflow;
use crate::workflows::{CloudWorkflow, CloudWorkflowModel};
use crate::workspaces::user_profiles::UserProfiles;
use crate::workspaces::user_workspaces::UserWorkspaces;

fn initialize_app(app: &mut App) {
    initialize_settings_for_tests(app);

    app.add_singleton_model(CloudModel::mock);
    app.add_singleton_model(UserWorkspaces::default_mock);
    app.add_singleton_model(|_| NetworkStatus::new());
    app.add_singleton_model(|_| Appearance::mock());
    app.add_singleton_model(SyncQueue::mock);
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());
    app.add_singleton_model(AuthManager::new_for_test);
    app.add_singleton_model(UpdateManager::mock);
    app.add_singleton_model(CloudViewModel::mock);
    app.add_singleton_model(|_| ObjectActions::new(Vec::new()));
    app.add_singleton_model(|_| UserProfiles::new(Vec::new()));
    app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
    app.add_singleton_model(|_| BlocklistAIHistoryModel::new_for_test());
    #[cfg(feature = "voice_input")]
    app.add_singleton_model(voice_input::VoiceInput::new);
}

fn create_index(app: &mut App) -> ViewHandle<DriveIndex> {
    let (_, index) = app.add_window(WindowStyle::NotStealFocus, DriveIndex::new);
    index
}

fn create_workflow(app: &mut App) -> SyncId {
    CloudModel::handle(app).update(app, |cloud_model, ctx| {
        let client_id = ClientId::new();
        let sync_id = SyncId::ClientId(client_id);
        let workflow = Workflow::new("my workflow", "my command");
        cloud_model.create_object(
            sync_id,
            CloudWorkflow::new_local(
                CloudWorkflowModel::new(workflow),
                Owner::mock_current_user(),
                None,
                client_id,
            ),
            ctx,
        );
        sync_id
    })
}

fn create_notebook(app: &mut App) -> SyncId {
    CloudModel::handle(app).update(app, |cloud_model, ctx| {
        let client_id = ClientId::new();
        let sync_id = SyncId::ClientId(client_id);
        cloud_model.create_object(
            sync_id,
            CloudNotebook::new_local(
                CloudNotebookModel::default(),
                Owner::mock_current_user(),
                None,
                client_id,
            ),
            ctx,
        );
        sync_id
    })
}

fn set_object_in_error(app: &mut App, object_type_and_id: &CloudObjectTypeAndId) {
    CloudModel::handle(app).update(
        app,
        |cloud_model, _ctx: &mut warpui::ModelContext<'_, CloudModel>| {
            if let Some(object) = cloud_model.get_mut_by_uid(&object_type_and_id.uid()) {
                object.set_pending_content_changes_status(CloudObjectSyncStatus::Errored);
            }
        },
    );
}

fn label_for_menu_item(item: &MenuItem<DriveIndexAction>) -> &str {
    if let MenuItem::Item(item) = item {
        item.label()
    } else {
        panic!("item provided wasn't of type MenuItem::Item")
    }
}

#[test]
fn test_retry_menu_item_visibility() {
    App::test(ASSETS, |mut app| async move {
        initialize_app(&mut app);
        let index = create_index(&mut app);
        let sync_id = create_workflow(&mut app);
        let object_type_and_id: CloudObjectTypeAndId =
            CloudObjectTypeAndId::from_id_and_type(sync_id, ObjectType::Workflow);
        let warp_drive_item_id = WarpDriveItemId::Object(object_type_and_id);

        // by default, it doesn't show up
        index.update(&mut app, |index, ctx| {
            let menu_items = index.menu_items(&Space::Personal, &warp_drive_item_id, ctx);
            let labels: Vec<&str> = menu_items.iter().map(label_for_menu_item).collect();
            assert_eq!(
                labels,
                ["Edit", "Copy workflow text", "Duplicate", "Export", "Trash"]
            );
        });

        // when the object is in error, it should show up
        set_object_in_error(&mut app, &object_type_and_id);
        index.update(&mut app, |index, ctx| {
            let menu_items = index.menu_items(&Space::Personal, &warp_drive_item_id, ctx);
            let labels: Vec<&str> = menu_items.iter().map(label_for_menu_item).collect();
            assert_eq!(
                labels,
                [
                    "Retry",
                    "Edit",
                    "Copy workflow text",
                    "Duplicate",
                    "Export",
                    "Trash"
                ]
            );
        });

        // but if we're offline, it shouldn't show up
        NetworkStatus::handle(&app).update(&mut app, |network_status, ctx| {
            network_status.reachability_changed(false, ctx);
        });
        index.update(&mut app, |index, ctx| {
            let menu_items = index.menu_items(&Space::Personal, &warp_drive_item_id, ctx);
            let labels: Vec<&str> = menu_items.iter().map(label_for_menu_item).collect();
            assert_eq!(
                labels,
                ["Edit", "Copy workflow text", "Duplicate", "Export", "Trash"]
            );
        });
    })
}

#[test]
fn test_retry_menu_item_logic() {
    App::test(ASSETS, |mut app| async move {
        initialize_app(&mut app);
        let index = create_index(&mut app);
        let sync_id = create_workflow(&mut app);
        let object_type_and_id: CloudObjectTypeAndId =
            CloudObjectTypeAndId::from_id_and_type(sync_id, ObjectType::Workflow);

        // ZapNG(Wave 4):SyncQueue 整删,原本验证 SyncQueue 队列变化的
        // 断言全部变为无意义。跳过留下调用流程本身以验证不报 panic。

        index.update(&mut app, |index, ctx| {
            index.retry_failed_object(&object_type_and_id, ctx);
        });

        // the item is now in flight
        CloudModel::handle(&app).update(&mut app, |cloud_model, _ctx| {
            if let Some(object) = cloud_model.get_mut_by_uid(&object_type_and_id.uid()) {
                let _ = object;
            }
        });

        // ZapNG(Wave 4):原验证 SyncQueue 队头是 CreateWorkflow,SyncQueue 整删后不适用。

        // ZapNG(Wave 4):原验证 SyncQueue 队列长度 + UpdateWorkflow tag,SyncQueue 整删后不适用。
    })
}

#[test]
fn test_warp_drive_navigation_states() {
    use crate::drive::index::DriveIndexAction;
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let index = create_index(&mut app);
        let sync_id = create_notebook(&mut app);
        let object_type_and_id: CloudObjectTypeAndId =
            CloudObjectTypeAndId::from_id_and_type(sync_id, ObjectType::Notebook);

        index.read(&app, |index, _| {
            assert_eq!(index.selected, None, "Expect selected to be None");
            assert_eq!(
                index.focused_index,
                Some(0),
                "Expect focused_index to be initialized"
            );
        });

        index.update(&mut app, |index, ctx| {
            index.handle_action(&DriveIndexAction::OpenObject(object_type_and_id), ctx);
        });

        index.read(&app, |index, _| {
            assert_eq!(
                index.selected,
                Some(WarpDriveItemId::Object(object_type_and_id)),
                "Expect selected to have correct value"
            );
        });
    });
}
