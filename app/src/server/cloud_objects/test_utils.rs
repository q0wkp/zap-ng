// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-License-Identifier: AGPL-3.0-only

//! Test setup shared by the Drive object update manager's own tests: an app with the models the
//! manager expects, a queue pointed at one object client, and a client mock whose background
//! polling fails so tests keep the objects they add themselves.

use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::Arc;

use cloud_object_client::{MockObjectClient, ObjectClient};
use warpui::{App, ModelHandle, SingletonEntity};

use super::update_manager::UpdateManager;
use crate::auth::{AuthManager, AuthStateProvider};
use crate::cloud_object::model::actions::ObjectActions;
use crate::cloud_object::model::persistence::{CloudModel, CloudModelEvent};
use crate::network::NetworkStatus;
use crate::persistence::ModelEvent;
use crate::server::sync_queue::SyncQueue;
use crate::workspaces::user_profiles::UserProfiles;
use crate::workspaces::user_workspaces::UserWorkspaces;

/// The size of the bounded channel that we use to queue persistence/sqlite-related events.
const CHANNEL_SIZE: usize = 128;

pub struct UpdateManagerStruct {
    pub update_manager: ModelHandle<UpdateManager>,
    pub receiver: Receiver<ModelEvent>,
    pub cloud_model_events: async_channel::Receiver<CloudModelEvent>,
}

pub fn initialize_app(app: &mut App) {
    app.add_singleton_model(|_| NetworkStatus::new());
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());
    app.add_singleton_model(AuthManager::new_for_test);
    app.add_singleton_model(CloudModel::mock);
    app.add_singleton_model(UserWorkspaces::default_mock);
    app.add_singleton_model(|_| ObjectActions::new(Vec::new()));
}

pub fn create_update_manager_struct(
    app: &mut App,
    server_api: Arc<dyn ObjectClient>,
) -> UpdateManagerStruct {
    let (sender, receiver) = sync_channel(CHANNEL_SIZE);

    // The sync queue can't be mocked; it needs to use the same client as the UpdateManager.
    app.add_singleton_model(|ctx| {
        SyncQueue::new_optional(Default::default(), Some(server_api.clone()), ctx)
    });
    let update_manager = app
        .add_singleton_model(|ctx| UpdateManager::new(Some(sender.clone()), Some(server_api), ctx));

    app.add_singleton_model(|_| UserProfiles::new(Vec::new()));

    // Set up the sync queue in a dequeueing state.
    SyncQueue::handle(app).update(app, |sync_queue, ctx| {
        sync_queue.start_dequeueing(ctx);
    });

    let cloud_model_events = app.update(|ctx| {
        let (tx, rx) = async_channel::unbounded();
        ctx.subscribe_to_model(&CloudModel::handle(ctx), move |_, event, _| {
            let _ = tx.try_send(event.clone());
        });
        rx
    });

    // The start of polling is normally triggered at the end of authentication; the tests start it
    // explicitly, after the UpdateManager exists, so that polling uses the client under test.
    update_manager.update(app, |update_manager, ctx| {
        update_manager.start_polling_for_updated_objects(ctx);
    });

    UpdateManagerStruct {
        update_manager,
        receiver,
        cloud_model_events,
    }
}

/// A baseline [`MockObjectClient`] with the common mocks: the background poll always fails, so
/// the objects that a test adds to `CloudModel` are not cleared out from under it.
pub fn mock_server_api() -> MockObjectClient {
    let mut mock_object_client = MockObjectClient::new();
    mock_object_client
        .expect_fetch_changed_objects()
        .returning(|_, _| Err(anyhow::anyhow!("Ignoring background refresh in tests")));
    mock_object_client
}
