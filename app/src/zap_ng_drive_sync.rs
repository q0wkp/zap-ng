// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Builds ZapNG's Drive client from the settings the user chose: the storage backend, its
//! non-secret settings from `zap-ng.toml`, and its secrets from the OS keychain. Opening the store
//! derives the encryption key from the sync passphrase and is done off the main thread; a wrong
//! passphrase or an unreachable store comes back as an error and leaves Drive sync off.

use std::sync::Arc;

use cloud_object_client::ObjectClient;
use http_client::proxy::{FollowingClient, ProxyConfig};
use settings::Setting;
use warpui::{AppContext, Entity, ModelContext, SingletonEntity};
use zap_ng_drive_client::DriveObjectClient;
use zap_ng_sync::SyncPlatform;
use zap_ng_sync::store::encrypted::EncryptedStore;
use zap_ng_sync::store::gist::GistStore;
use zap_ng_sync::store::s3::{S3Config, S3Store};
use zap_ng_sync::store::webdav::{WebDavConfig, WebDavStore};
use zap_ng_sync::store::{AnyStore, HttpClient, StoreError};

use crate::cloud_object::model::persistence::CloudModel;
use crate::server::cloud_objects::listener::Listener;
use crate::server::cloud_objects::update_manager::UpdateManager;
use crate::server::sync_queue::{QueueItem, SyncQueue};
use crate::settings::{
    CloudSyncSettings, CloudSyncTokenStore, DRIVE_GIST_TOKEN_KEY, DRIVE_PASSPHRASE_KEY,
    DRIVE_S3_SECRET_KEY, DRIVE_WEBDAV_PASSWORD_KEY, DriveSyncBackend,
};
use crate::view_components::DismissibleToast;
use crate::workspace::ToastStack;

/// Everything needed to open the Drive store, with its secrets taken from the keychain.
#[derive(Clone, Debug)]
pub struct DriveSyncConfig {
    pub backend: DriveSyncBackend,
    pub s3_endpoint: String,
    pub s3_region: String,
    pub s3_bucket: String,
    pub s3_prefix: String,
    pub s3_path_style: bool,
    pub s3_access_key_id: String,
    pub s3_secret_access_key: String,
    pub webdav_url: String,
    pub webdav_username: String,
    pub webdav_password: String,
    pub gist_platform: SyncPlatform,
    pub gist_token: String,
    pub passphrase: String,
}

fn secret(ctx: &warpui::AppContext, key: &str) -> String {
    CloudSyncTokenStore::as_ref(ctx)
        .get(key)
        .unwrap_or_default()
        .to_string()
}

impl DriveSyncConfig {
    /// Reads the settings and keychain on the main thread; [`Self::open`] does the slow work.
    pub fn from_app(ctx: &warpui::AppContext) -> Self {
        let settings = CloudSyncSettings::as_ref(ctx);
        Self {
            backend: *settings.drive_sync_backend.value(),
            s3_endpoint: settings.drive_sync_s3_endpoint.value().clone(),
            s3_region: settings.drive_sync_s3_region.value().clone(),
            s3_bucket: settings.drive_sync_s3_bucket.value().clone(),
            s3_prefix: settings.drive_sync_s3_prefix.value().clone(),
            s3_path_style: *settings.drive_sync_s3_path_style.value(),
            s3_access_key_id: settings.drive_sync_s3_access_key_id.value().clone(),
            s3_secret_access_key: secret(ctx, DRIVE_S3_SECRET_KEY),
            webdav_url: settings.drive_sync_webdav_url.value().clone(),
            webdav_username: settings.drive_sync_webdav_username.value().clone(),
            webdav_password: secret(ctx, DRIVE_WEBDAV_PASSWORD_KEY),
            gist_platform: settings.drive_sync_gist_platform.value().to_sync_platform(),
            gist_token: secret(ctx, DRIVE_GIST_TOKEN_KEY),
            passphrase: secret(ctx, DRIVE_PASSPHRASE_KEY),
        }
    }

    /// Opens the encrypted store and wraps it in ZapNG's object client. Call this off the main
    /// thread: deriving the key takes a moment and the store may answer slowly.
    pub async fn open(self) -> Result<Arc<dyn ObjectClient>, String> {
        self.open_store().await.map_err(open_error)
    }

    async fn open_store(self) -> Result<Arc<dyn ObjectClient>, StoreError> {
        let store = self.open_encrypted().await?;
        Ok(Arc::new(DriveObjectClient::new(
            store,
            crate::auth::TEST_USER_UID.to_string(),
        )))
    }

    /// Opens the storage itself, encrypted with the sync passphrase. The SSH profiles are kept in it too, where
    /// the user chose so, whether Drive sync is on or not. Call this off the main thread, as [`Self::open`].
    pub async fn open_encrypted(self) -> Result<EncryptedStore<AnyStore>, StoreError> {
        let client = FollowingClient::new(ProxyConfig::client_builder)?;
        let http: HttpClient = Box::new(move || client.current());
        let backend = match self.backend {
            DriveSyncBackend::S3 => AnyStore::S3(S3Store::new(
                S3Config {
                    endpoint: self.s3_endpoint,
                    region: self.s3_region,
                    bucket: self.s3_bucket,
                    prefix: self.s3_prefix,
                    access_key_id: self.s3_access_key_id,
                    secret_access_key: self.s3_secret_access_key,
                    path_style: self.s3_path_style,
                },
                http,
            )?),
            DriveSyncBackend::WebDav => AnyStore::WebDav(WebDavStore::new(
                WebDavConfig {
                    url: self.webdav_url,
                    username: self.webdav_username,
                    password: self.webdav_password,
                },
                http,
            )?),
            DriveSyncBackend::Gist if self.gist_platform == SyncPlatform::DriveStorage => {
                return Err(StoreError::Config(
                    "the gist platform must be git_hub or gitee".into(),
                ));
            }
            DriveSyncBackend::Gist => {
                AnyStore::Gist(GistStore::new(self.gist_platform, self.gist_token, http))
            }
        };
        EncryptedStore::open(backend, &self.passphrase).await
    }
}

fn open_error(error: StoreError) -> String {
    crate::t!("settings-drive-sync-error-open", detail = error.to_string())
}

/// Hands the opened store to the queue, the change listener and the UpdateManager. This is the
/// single path for turning Drive sync on, both at startup and from the settings page.
pub fn enable_drive_sync(client: Arc<dyn ObjectClient>, ctx: &mut AppContext) {
    let objects = CloudModel::as_ref(ctx)
        .cloud_objects()
        .map(|object| object.clone_box())
        .collect::<Vec<_>>();
    SyncQueue::handle(ctx).update(ctx, |queue, ctx| {
        // Objects made while sync was off still have client ids; enqueueing them uploads them.
        for item in QueueItem::from_cached_objects(objects.into_iter()) {
            queue.enqueue(item, ctx);
        }
        queue.set_object_client(Some(client.clone()), ctx);
        queue.start_dequeueing(ctx);
    });
    UpdateManager::handle(ctx).update(ctx, |manager, ctx| {
        manager.set_object_client(Some(client.clone()), ctx);
    });
    Listener::handle(ctx).update(ctx, |listener, ctx| {
        listener.set_object_client(Some(client), ctx);
    });
}

/// Stops every upload and poll. Local objects stay exactly as they are.
pub fn disable_drive_sync(ctx: &mut AppContext) {
    SyncQueue::handle(ctx).update(ctx, |queue, ctx| {
        // Anything still queued describes local state that may have changed while sync was on;
        // turning it back on enqueues the current objects again.
        queue.clear();
        queue.set_object_client(None, ctx);
    });
    UpdateManager::handle(ctx).update(ctx, |manager, ctx| {
        manager.set_object_client(None, ctx);
    });
    Listener::handle(ctx).update(ctx, |listener, ctx| {
        listener.set_object_client(None, ctx);
    });
}

/// Whether opening the store may work later without the user doing anything: the network or the service was
/// unavailable. A wrong passphrase, refused credentials or a bad configuration will not mend themselves.
fn is_retryable(error: &StoreError) -> bool {
    matches!(
        error,
        StoreError::Network(_)
            | StoreError::Http {
                status: 500..=599,
                ..
            }
    )
}

/// The longest wait between two attempts to open the store at startup.
const MAX_RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(600);

fn show_error(message: String, ctx: &mut AppContext) {
    log::warn!("{message}");
    let window_ids = ctx.window_ids().collect::<Vec<_>>();
    for window_id in window_ids {
        ToastStack::handle(ctx).update(ctx, |toasts, ctx| {
            toasts.add_ephemeral_toast(DismissibleToast::error(message.clone()), window_id, ctx);
        });
    }
}

/// Opens the store, off the main thread, when Drive sync was on at the last shutdown. Startup only registers
/// this model; it never waits for the store. The user's setting is never changed here: when the store cannot be
/// reached (offline at startup), the user is told once and the store is tried again in the background with a
/// growing delay; when it cannot work (wrong passphrase, refused credentials), the user is told and sync waits
/// for the settings to change.
pub struct DriveSyncStartup;

impl DriveSyncStartup {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        if *CloudSyncSettings::as_ref(ctx).drive_sync_enabled.value() {
            Self::try_open(std::time::Duration::from_secs(15), true, ctx);
        }
        Self
    }

    fn try_open(next_delay: std::time::Duration, first: bool, ctx: &mut ModelContext<Self>) {
        let config = DriveSyncConfig::from_app(ctx);
        ctx.spawn(
            async move { config.open_store().await },
            move |_, result, ctx| {
                // The user may have turned sync off, or on from the settings page, meanwhile.
                if !*CloudSyncSettings::as_ref(ctx).drive_sync_enabled.value()
                    || UpdateManager::as_ref(ctx).object_client().is_some()
                {
                    return;
                }
                match result {
                    Ok(client) => enable_drive_sync(client, ctx),
                    Err(error) if is_retryable(&error) => {
                        if first {
                            show_error(
                                crate::t!(
                                    "settings-drive-sync-startup-retrying",
                                    detail = error.to_string()
                                ),
                                ctx,
                            );
                        }
                        ctx.spawn(
                            async move { async_io::Timer::after(next_delay).await },
                            move |_, _, ctx| {
                                Self::try_open((next_delay * 2).min(MAX_RETRY_DELAY), false, ctx)
                            },
                        );
                    }
                    Err(error) => show_error(
                        crate::t!(
                            "settings-drive-sync-startup-failure",
                            detail = open_error(error)
                        ),
                        ctx,
                    ),
                }
            },
        );
    }
}

impl Entity for DriveSyncStartup {
    type Event = ();
}

impl SingletonEntity for DriveSyncStartup {}
