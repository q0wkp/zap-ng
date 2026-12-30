// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

//! 云同步设置页面 — 平台选择、Token 配置、同步操作、状态显示
//!
// author: logic
// date: 2026-05-25

use http_client::proxy::client_builder;
use pathfinder_geometry::vector::vec2f;
use settings::Setting;
use warp_core::ui::appearance::Appearance;
use warpui::elements::{
    ChildAnchor, Container, CrossAxisAlignment, Dismiss, Element, Flex, MainAxisSize,
    MouseStateHandle, OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Stack,
    Text,
};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::ui_components::switch::SwitchStateHandle;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};
use zap_ng_ssh_manager::profiles::sync::ProfilesSyncProvider;
use zap_ng_ssh_manager::{DbVersionStore, KeychainSecretStore, SyncMetaRepository, with_conn};
use zap_ng_sync::store::AnyStore;
use zap_ng_sync::store::encrypted::EncryptedStore;
use zap_ng_sync::{
    GistClient, GistClientError, StoreDocument, SyncClient, SyncEngine, SyncEngineError,
    SyncPlatform, SyncResult,
};

use super::SettingsSection;
use super::settings_page::{
    AdditionalInfo, LocalOnlyIconState, MatchData, PageType, SettingsPageEvent, SettingsPageMeta,
    SettingsWidget, ToggleState, render_body_item,
};
use crate::editor::{EditorView, SingleLineEditorOptions, TextOptions};
use crate::settings::{
    CloudSyncSettings, CloudSyncTokenStore, DRIVE_GIST_TOKEN_KEY, DRIVE_PASSPHRASE_KEY,
    DRIVE_S3_SECRET_KEY, DRIVE_WEBDAV_PASSWORD_KEY, DriveSyncBackend, GITEE_TOKEN_KEY,
    GITHUB_TOKEN_KEY, SyncPlatformSetting,
};
use crate::ssh_profiles::{SshProfiles, SshProfilesEvent};
use crate::view_components::dropdown::{Dropdown, DropdownItem};
use crate::zap_ng_drive_sync::{DriveSyncConfig, disable_drive_sync, enable_drive_sync};

const INPUT_AREA_MAX_WIDTH: f32 = 420.0;
const BUTTON_PADDING: f32 = 6.0;
const DIALOG_WIDTH: f32 = 450.0;

/// 把 `zap_ng_sync` 的错误按当前 UI locale 渲染成用户可见文案。
///
/// `zap_ng_sync` 是独立 crate,不依赖 app 的 i18n 层,其 `Display` 是稳定英文(给 log 用)。
/// 本地化只能在 app crate 边界做:此处翻译错误类别前缀,内层 detail 仍是底层英文原文。
fn localize_sync_error(error: &SyncEngineError) -> String {
    match error {
        SyncEngineError::Crypto(detail) => {
            crate::t!("cloud-sync-error-crypto", detail = detail.clone())
        }
        SyncEngineError::Gist(detail) => {
            crate::t!("cloud-sync-error-gist", detail = detail.clone())
        }
        SyncEngineError::Store(detail) => {
            crate::t!("cloud-sync-error-store", detail = detail.clone())
        }
        SyncEngineError::NothingStored => crate::t!("cloud-sync-error-nothing-stored"),
        SyncEngineError::Provider(detail) => {
            crate::t!("cloud-sync-error-provider", detail = detail.clone())
        }
        SyncEngineError::Serialization(detail) => {
            crate::t!("cloud-sync-error-serialization", detail = detail.clone())
        }
        SyncEngineError::VersionStore(detail) => {
            crate::t!("cloud-sync-error-version-store", detail = detail.clone())
        }
    }
}

/// 同 [`localize_sync_error`],但针对 Gist 客户端错误(token 校验路径直接展示给用户)。
/// The engine that syncs with the storage of Drive sync, where `drive` says how to open it, and
/// otherwise with the account's gist. Where the user chose so when importing a Zap install, the
/// gist Zap synced to is renamed or copied to be ZapNG's at the first sync.
async fn sync_engine(
    drive: Option<DriveSyncConfig>,
) -> Result<SyncEngine<SyncClient<EncryptedStore<AnyStore>>>, String> {
    if let Some(drive) = drive {
        let store = drive
            .open_encrypted()
            .await
            .map_err(|e| localize_sync_error(&SyncEngineError::Store(e.to_string())))?;
        return Ok(SyncEngine::with_client(SyncClient::Store(
            StoreDocument::new(store),
        )));
    }
    let client = GistClient::new(client_builder());
    Ok(SyncEngine::with_client(SyncClient::Gist(
        match crate::plugins::zap_gist_takeover() {
            Some(how) => client.taking_over(zap_ng_sync::ZAP_GIST, how),
            None => client,
        },
    )))
}

/// Held while a sync runs. Every window has a page of its own that uploads a change by itself, and
/// each of them has to see what the one before it uploaded.
static SYNC_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How to open the storage a sync with `platform` goes to, where that is Drive sync's. Its
/// passphrase is `token`, read together with the platform.
fn drive_config(ctx: &AppContext, platform: SyncPlatform, token: &str) -> Option<DriveSyncConfig> {
    (platform == SyncPlatform::DriveStorage).then(|| DriveSyncConfig {
        passphrase: token.to_string(),
        ..DriveSyncConfig::from_app(ctx)
    })
}

/// The keychain entry of what a sync with `platform` needs: the access token, or the sync
/// passphrase, which is Drive sync's and only changed with its settings.
fn token_key(platform: SyncPlatform) -> &'static str {
    match platform {
        SyncPlatform::GitHub => GITHUB_TOKEN_KEY,
        SyncPlatform::Gitee => GITEE_TOKEN_KEY,
        SyncPlatform::DriveStorage => DRIVE_PASSPHRASE_KEY,
    }
}

fn missing_token_message(platform: SyncPlatform) -> String {
    match platform {
        SyncPlatform::DriveStorage => crate::t!("settings-drive-sync-error-missing-passphrase"),
        SyncPlatform::GitHub | SyncPlatform::Gitee => crate::t!(
            "settings-cloud-sync-token-not-configured",
            platform = platform.label().to_string()
        ),
    }
}

/// The synced section that carries the SSH profiles and their secrets.
fn ssh_profiles_provider() -> ProfilesSyncProvider<KeychainSecretStore> {
    ProfilesSyncProvider::new(
        warp_core::paths::config_local_dir().join(zap_ng_ssh_manager::profiles::SSH_DIRECTORY_NAME),
        KeychainSecretStore,
    )
    .with_not_converted(crate::plugins::migration_error("ssh").map(str::to_owned))
}

fn localize_gist_error(error: &GistClientError) -> String {
    match error {
        GistClientError::Request(inner) => {
            crate::t!("cloud-sync-gist-error-request", detail = inner.to_string())
        }
        GistClientError::NotFound => crate::t!("cloud-sync-gist-error-not-found"),
        GistClientError::NoToken => crate::t!("cloud-sync-gist-error-no-token"),
        GistClientError::Api { status, body } => crate::t!(
            "cloud-sync-gist-error-api",
            status = status.to_string(),
            body = body.clone()
        ),
        GistClientError::Store(detail) => {
            crate::t!("cloud-sync-error-store", detail = detail.clone())
        }
    }
}

/// 同步方向
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDirection {
    Upload,
    Download,
}

/// 同步状态
#[derive(Debug, Clone, Default)]
enum SyncState {
    #[default]
    Idle,
    Validating,
    TokenValid {
        username: String,
    },
    Syncing {
        platform: SyncPlatform,
        direction: SyncDirection,
    },
    Success {
        platform: SyncPlatform,
        direction: SyncDirection,
        version: i64,
    },
    AlreadyUpToDate {
        version: i64,
    },
    Failed {
        message: String,
    },
    Conflict {
        local_version: i64,
        remote_version: i64,
        platform: SyncPlatform,
    },
}

/// 云同步设置页面的操作
#[derive(Debug, Clone, PartialEq)]
pub enum CloudSyncPageAction {
    /// 切换同步平台
    SetPlatform(SyncPlatformSetting),
    /// 保存当前平台的 Token
    SaveToken,
    /// 清除当前平台的 Token
    ClearToken,
    /// Token 验证完成。platform/token 由 SaveToken 时捕获,避免与 SetPlatform 竞态
    TokenValidated {
        platform_setting: SyncPlatformSetting,
        token: String,
        result: Result<String, String>,
    },
    /// 请求上传同步（弹出确认弹窗,避免误覆盖云端历史）
    Upload,
    /// 下载同步（使用当前选中平台）
    Download,
    /// 异步同步完成回调
    SyncComplete {
        platform: SyncPlatform,
        direction: SyncDirection,
        result: Result<SyncResult, String>,
    },
    /// 强制上传（覆盖远程）
    ForceUpload { platform: SyncPlatform },
    /// 取消冲突弹窗
    CancelConflict,
    /// 确认下载
    ConfirmDownload { platform: SyncPlatform },
    /// 取消下载确认
    CancelDownloadConfirm,
    /// 确认上传 — token 在 View 字段中捕获,无需通过 action 传递(避免 String clone 开销)
    ConfirmUpload { platform: SyncPlatform },
    /// 取消上传确认
    CancelUploadConfirm,
    /// 切换自动同步开关
    ToggleAutoSync,
    /// Turn Drive sync through the user's own storage on or off.
    ToggleDriveSync,
    /// Choose where Drive sync keeps its encrypted objects.
    SetDriveBackend(DriveSyncBackend),
    /// Choose the gist platform Drive sync uses, apart from the SSH host gist.
    SetDriveGistPlatform(SyncPlatformSetting),
    /// Write the Drive fields and keychain secrets.
    SaveDriveSettings,
    /// Open the configured store once, without turning sync on.
    TestDriveConnection,
    /// The result of opening the store from the settings page.
    DriveConnectionTested { result: Result<String, String> },
    /// Toggle path-style addressing for S3.
    ToggleDriveS3PathStyle,
}

/// 云同步设置页面视图
pub struct CloudSyncPageView {
    page: PageType<Self>,
    platform_dropdown: ViewHandle<Dropdown<CloudSyncPageAction>>,
    token_editor: ViewHandle<EditorView>,
    save_state: MouseStateHandle,
    clear_state: MouseStateHandle,
    upload_mouse: MouseStateHandle,
    download_mouse: MouseStateHandle,
    conflict_force_mouse: MouseStateHandle,
    conflict_cancel_mouse: MouseStateHandle,
    sync_state: SyncState,
    conflict_visible: bool,
    conflict_local_version: i64,
    conflict_remote_version: i64,
    conflict_platform: SyncPlatform,
    /// 进入 Conflict 状态时捕获的 token,Force Upload 时使用,避免确认期间用户切平台
    conflict_token: String,
    download_confirm_visible: bool,
    download_confirm_platform: SyncPlatform,
    /// 打开下载确认弹窗时捕获的 token 快照,Confirm 时直接使用,
    /// 避免确认过程中用户切平台或 ClearToken 导致 spawn 用错凭据
    download_confirm_token: String,
    download_confirm_mouse: MouseStateHandle,
    download_confirm_cancel_mouse: MouseStateHandle,
    upload_confirm_visible: bool,
    upload_confirm_platform: SyncPlatform,
    upload_confirm_token: String,
    upload_confirm_mouse: MouseStateHandle,
    upload_confirm_cancel_mouse: MouseStateHandle,
    cached_version: String,
    cached_last_sync_time: String,
    cached_last_sync_platform: String,
    has_valid_token: bool,
    /// 自动同步开关状态
    auto_sync_mouse: MouseStateHandle,
    auto_sync_switch: SwitchStateHandle,
    /// 自动同步抑制计数 — 大于 0 时跳过 SSH profile 变更触发的自动上传，每次事件递减
    suppress_auto_upload: u8,
    drive_switch: SwitchStateHandle,
    drive_backend_dropdown: ViewHandle<Dropdown<CloudSyncPageAction>>,
    drive_s3_endpoint_editor: ViewHandle<EditorView>,
    drive_s3_region_editor: ViewHandle<EditorView>,
    drive_s3_bucket_editor: ViewHandle<EditorView>,
    drive_s3_prefix_editor: ViewHandle<EditorView>,
    drive_s3_access_key_editor: ViewHandle<EditorView>,
    drive_s3_secret_key_editor: ViewHandle<EditorView>,
    drive_s3_path_style_switch: SwitchStateHandle,
    drive_webdav_url_editor: ViewHandle<EditorView>,
    drive_webdav_username_editor: ViewHandle<EditorView>,
    drive_webdav_password_editor: ViewHandle<EditorView>,
    drive_gist_dropdown: ViewHandle<Dropdown<CloudSyncPageAction>>,
    drive_gist_token_editor: ViewHandle<EditorView>,
    drive_passphrase_editor: ViewHandle<EditorView>,
    drive_save_mouse: MouseStateHandle,
    drive_test_mouse: MouseStateHandle,
    drive_test_state: Option<Result<String, String>>,
}

/// 构造 Token 密码编辑器
fn build_token_editor(
    ctx: &mut ViewContext<CloudSyncPageView>,
    placeholder: &str,
) -> ViewHandle<EditorView> {
    build_text_editor(ctx, placeholder, true)
}

fn build_text_editor(
    ctx: &mut ViewContext<CloudSyncPageView>,
    placeholder: &str,
    is_password: bool,
) -> ViewHandle<EditorView> {
    let placeholder = placeholder.to_string();
    ctx.add_typed_action_view(move |ctx| {
        let appearance = Appearance::as_ref(ctx);
        let options = SingleLineEditorOptions {
            is_password,
            text: TextOptions {
                font_size_override: Some(appearance.ui_font_size()),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut editor = EditorView::single_line(options, ctx);
        editor.set_placeholder_text(placeholder.clone(), ctx);
        editor
    })
}

/// 从 CloudSyncSettings 同步 Dropdown 选中状态
fn sync_from_settings(me: &mut CloudSyncPageView, ctx: &mut ViewContext<CloudSyncPageView>) {
    let platform = *CloudSyncSettings::as_ref(ctx).sync_platform.value();

    let label = platform.label().to_string();
    me.platform_dropdown.update(ctx, |dropdown, ctx| {
        dropdown.set_selected_by_name(&label, ctx);
    });
}

/// 从 CloudSyncTokenStore 加载当前平台的 Token 到编辑器
fn load_token_from_store(me: &mut CloudSyncPageView, ctx: &mut ViewContext<CloudSyncPageView>) {
    let platform = *CloudSyncSettings::as_ref(ctx).sync_platform.value();
    let mut token = current_token(ctx);
    me.has_valid_token = !token.is_empty();
    if platform == SyncPlatformSetting::DriveStorage {
        // The passphrase is shown with the settings of Drive sync alone.
        token.clear();
    }
    me.token_editor.update(ctx, |editor, ctx| {
        if editor.buffer_text(ctx) != token {
            editor.set_buffer_text(&token, ctx);
        }
    });
}

/// 获取当前选中平台对应的 Token（从 OS 密钥库读取）
fn current_token(ctx: &AppContext) -> String {
    let platform = *CloudSyncSettings::as_ref(ctx).sync_platform.value();
    token_for_platform(ctx, platform.to_sync_platform())
}

/// 获取指定 SyncPlatform 对应的 Token,不依赖当前 dropdown 选中状态。
/// 用于 force_upload 重新捕获场景:必须读取冲突所属 platform 的 token,
/// 而非用户在冲突期间可能切换到的新 platform。
fn token_for_platform(ctx: &AppContext, platform: SyncPlatform) -> String {
    CloudSyncTokenStore::as_ref(ctx)
        .get(token_key(platform))
        .unwrap_or("")
        .to_string()
}

fn set_editor_text(
    editor: &mut ViewHandle<EditorView>,
    text: &str,
    ctx: &mut ViewContext<CloudSyncPageView>,
) {
    editor.update(ctx, |editor, ctx| {
        if editor.buffer_text(ctx) != text {
            editor.set_buffer_text(text, ctx);
        }
    });
}

fn drive_secret(ctx: &AppContext, key: &str) -> String {
    CloudSyncTokenStore::as_ref(ctx)
        .get(key)
        .unwrap_or_default()
        .to_string()
}

fn load_drive_settings(me: &mut CloudSyncPageView, ctx: &mut ViewContext<CloudSyncPageView>) {
    let (
        backend,
        gist_platform,
        endpoint,
        region,
        bucket,
        prefix,
        access_key,
        webdav_url,
        webdav_username,
    ) = {
        let settings = CloudSyncSettings::as_ref(ctx);
        (
            *settings.drive_sync_backend.value(),
            *settings.drive_sync_gist_platform.value(),
            settings.drive_sync_s3_endpoint.value().clone(),
            settings.drive_sync_s3_region.value().clone(),
            settings.drive_sync_s3_bucket.value().clone(),
            settings.drive_sync_s3_prefix.value().clone(),
            settings.drive_sync_s3_access_key_id.value().clone(),
            settings.drive_sync_webdav_url.value().clone(),
            settings.drive_sync_webdav_username.value().clone(),
        )
    };
    let s3_secret = drive_secret(ctx, DRIVE_S3_SECRET_KEY);
    let webdav_password = drive_secret(ctx, DRIVE_WEBDAV_PASSWORD_KEY);
    let gist_token = drive_secret(ctx, DRIVE_GIST_TOKEN_KEY);
    let passphrase = drive_secret(ctx, DRIVE_PASSPHRASE_KEY);

    me.drive_backend_dropdown.update(ctx, |dropdown, ctx| {
        dropdown.set_selected_by_name(backend.label(), ctx);
    });
    me.drive_gist_dropdown.update(ctx, |dropdown, ctx| {
        dropdown.set_selected_by_name(gist_platform.label(), ctx);
    });
    set_editor_text(&mut me.drive_s3_endpoint_editor, &endpoint, ctx);
    set_editor_text(&mut me.drive_s3_region_editor, &region, ctx);
    set_editor_text(&mut me.drive_s3_bucket_editor, &bucket, ctx);
    set_editor_text(&mut me.drive_s3_prefix_editor, &prefix, ctx);
    set_editor_text(&mut me.drive_s3_access_key_editor, &access_key, ctx);
    set_editor_text(&mut me.drive_s3_secret_key_editor, &s3_secret, ctx);
    set_editor_text(&mut me.drive_webdav_url_editor, &webdav_url, ctx);
    set_editor_text(&mut me.drive_webdav_username_editor, &webdav_username, ctx);
    set_editor_text(&mut me.drive_webdav_password_editor, &webdav_password, ctx);
    set_editor_text(&mut me.drive_gist_token_editor, &gist_token, ctx);
    set_editor_text(&mut me.drive_passphrase_editor, &passphrase, ctx);
}

fn save_drive_settings(me: &mut CloudSyncPageView, ctx: &mut ViewContext<CloudSyncPageView>) {
    let endpoint = me.drive_s3_endpoint_editor.as_ref(ctx).buffer_text(ctx);
    let region = me.drive_s3_region_editor.as_ref(ctx).buffer_text(ctx);
    let bucket = me.drive_s3_bucket_editor.as_ref(ctx).buffer_text(ctx);
    let prefix = me.drive_s3_prefix_editor.as_ref(ctx).buffer_text(ctx);
    let access_key = me.drive_s3_access_key_editor.as_ref(ctx).buffer_text(ctx);
    let s3_secret = me.drive_s3_secret_key_editor.as_ref(ctx).buffer_text(ctx);
    let webdav_url = me.drive_webdav_url_editor.as_ref(ctx).buffer_text(ctx);
    let webdav_username = me.drive_webdav_username_editor.as_ref(ctx).buffer_text(ctx);
    let webdav_password = me.drive_webdav_password_editor.as_ref(ctx).buffer_text(ctx);
    let gist_token = me.drive_gist_token_editor.as_ref(ctx).buffer_text(ctx);
    let passphrase = me.drive_passphrase_editor.as_ref(ctx).buffer_text(ctx);

    CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
        let _ = settings.drive_sync_s3_endpoint.set_value(endpoint, ctx);
        let _ = settings.drive_sync_s3_region.set_value(region, ctx);
        let _ = settings.drive_sync_s3_bucket.set_value(bucket, ctx);
        let _ = settings.drive_sync_s3_prefix.set_value(prefix, ctx);
        let _ = settings
            .drive_sync_s3_access_key_id
            .set_value(access_key, ctx);
        let _ = settings.drive_sync_webdav_url.set_value(webdav_url, ctx);
        let _ = settings
            .drive_sync_webdav_username
            .set_value(webdav_username, ctx);
    });
    CloudSyncTokenStore::handle(ctx).update(ctx, |store: &mut CloudSyncTokenStore, ctx| {
        store.set(DRIVE_S3_SECRET_KEY, s3_secret, ctx);
        store.set(DRIVE_WEBDAV_PASSWORD_KEY, webdav_password, ctx);
        store.set(DRIVE_GIST_TOKEN_KEY, gist_token, ctx);
        store.set(DRIVE_PASSPHRASE_KEY, passphrase, ctx);
    });
    me.has_valid_token = !current_token(ctx).is_empty();
}

impl CloudSyncPageView {
    /// 创建云同步设置页面
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let platform_dropdown = ctx.add_typed_action_view(Dropdown::<CloudSyncPageAction>::new);
        platform_dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_items(
                vec![
                    DropdownItem::new(
                        SyncPlatformSetting::GitHub.label(),
                        CloudSyncPageAction::SetPlatform(SyncPlatformSetting::GitHub),
                    ),
                    DropdownItem::new(
                        SyncPlatformSetting::Gitee.label(),
                        CloudSyncPageAction::SetPlatform(SyncPlatformSetting::Gitee),
                    ),
                    DropdownItem::new(
                        SyncPlatformSetting::DriveStorage.label(),
                        CloudSyncPageAction::SetPlatform(SyncPlatformSetting::DriveStorage),
                    ),
                ],
                ctx,
            );
        });

        let token_editor =
            build_token_editor(ctx, &crate::t!("settings-cloud-sync-token-placeholder"));

        let drive_backend_dropdown =
            ctx.add_typed_action_view(Dropdown::<CloudSyncPageAction>::new);
        drive_backend_dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_items(
                vec![
                    DropdownItem::new(
                        DriveSyncBackend::S3.label(),
                        CloudSyncPageAction::SetDriveBackend(DriveSyncBackend::S3),
                    ),
                    DropdownItem::new(
                        DriveSyncBackend::WebDav.label(),
                        CloudSyncPageAction::SetDriveBackend(DriveSyncBackend::WebDav),
                    ),
                    DropdownItem::new(
                        DriveSyncBackend::Gist.label(),
                        CloudSyncPageAction::SetDriveBackend(DriveSyncBackend::Gist),
                    ),
                ],
                ctx,
            );
        });

        let drive_gist_dropdown = ctx.add_typed_action_view(Dropdown::<CloudSyncPageAction>::new);
        drive_gist_dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_items(
                vec![
                    DropdownItem::new(
                        SyncPlatformSetting::GitHub.label(),
                        CloudSyncPageAction::SetDriveGistPlatform(SyncPlatformSetting::GitHub),
                    ),
                    DropdownItem::new(
                        SyncPlatformSetting::Gitee.label(),
                        CloudSyncPageAction::SetDriveGistPlatform(SyncPlatformSetting::Gitee),
                    ),
                ],
                ctx,
            );
        });

        let drive_s3_endpoint_editor = build_text_editor(ctx, "https://...", false);
        let drive_s3_region_editor = build_text_editor(ctx, "us-east-1", false);
        let drive_s3_bucket_editor = build_text_editor(ctx, "bucket", false);
        let drive_s3_prefix_editor = build_text_editor(ctx, "zap-ng", false);
        let drive_s3_access_key_editor = build_text_editor(ctx, "AKIA...", false);
        let drive_s3_secret_key_editor = build_text_editor(ctx, "", true);
        let drive_webdav_url_editor = build_text_editor(ctx, "https://.../ZapNG", false);
        let drive_webdav_username_editor = build_text_editor(ctx, "user", false);
        let drive_webdav_password_editor = build_text_editor(ctx, "", true);
        let drive_gist_token_editor = build_text_editor(ctx, "", true);
        let drive_passphrase_editor = build_text_editor(ctx, "", true);

        ctx.subscribe_to_model(
            &CloudSyncSettings::handle(ctx),
            |me: &mut Self, _, _, ctx| {
                sync_from_settings(me, ctx);
                ctx.notify();
            },
        );

        let mut me = Self {
            page: PageType::new_monolith(CloudSyncPageWidget, None, true),
            platform_dropdown,
            token_editor,
            save_state: MouseStateHandle::default(),
            clear_state: MouseStateHandle::default(),
            upload_mouse: MouseStateHandle::default(),
            download_mouse: MouseStateHandle::default(),
            conflict_force_mouse: MouseStateHandle::default(),
            conflict_cancel_mouse: MouseStateHandle::default(),
            sync_state: SyncState::Idle,
            conflict_visible: false,
            conflict_local_version: 0,
            conflict_remote_version: 0,
            conflict_platform: SyncPlatform::GitHub,
            conflict_token: String::new(),
            download_confirm_visible: false,
            download_confirm_platform: SyncPlatform::GitHub,
            download_confirm_token: String::new(),
            download_confirm_mouse: MouseStateHandle::default(),
            download_confirm_cancel_mouse: MouseStateHandle::default(),
            upload_confirm_visible: false,
            upload_confirm_platform: SyncPlatform::GitHub,
            upload_confirm_token: String::new(),
            upload_confirm_mouse: MouseStateHandle::default(),
            upload_confirm_cancel_mouse: MouseStateHandle::default(),
            cached_version: String::new(),
            cached_last_sync_time: String::new(),
            cached_last_sync_platform: String::new(),
            has_valid_token: false,
            auto_sync_mouse: MouseStateHandle::default(),
            auto_sync_switch: SwitchStateHandle::default(),
            suppress_auto_upload: 0,
            drive_switch: SwitchStateHandle::default(),
            drive_backend_dropdown,
            drive_s3_endpoint_editor,
            drive_s3_region_editor,
            drive_s3_bucket_editor,
            drive_s3_prefix_editor,
            drive_s3_access_key_editor,
            drive_s3_secret_key_editor,
            drive_s3_path_style_switch: SwitchStateHandle::default(),
            drive_webdav_url_editor,
            drive_webdav_username_editor,
            drive_webdav_password_editor,
            drive_gist_dropdown,
            drive_gist_token_editor,
            drive_passphrase_editor,
            drive_save_mouse: MouseStateHandle::default(),
            drive_test_mouse: MouseStateHandle::default(),
            drive_test_state: None,
        };

        load_drive_settings(&mut me, ctx);

        // 订阅 SSH 树变更事件，用于自动同步上传
        ctx.subscribe_to_model(
            &SshProfiles::handle(ctx),
            move |me: &mut Self, _, event, ctx| {
                me.handle_ssh_profiles_changed(event, ctx);
            },
        );

        me.refresh_sync_cache();
        // 启动时自动下载：如果 auto_sync 启用且有有效 token，异步下载
        me.start_auto_sync(ctx);
        sync_from_settings(&mut me, ctx);
        load_token_from_store(&mut me, ctx);
        me
    }

    /// 构造当前应作为 overlay 渲染的模态(冲突 / 下载确认 / 上传确认)。
    /// 由 CloudSyncPageWidget::render 内的 Stack 用 ParentOffsetBounds::WindowByPosition 居中,
    /// 必须从本 View 的 render 路径调用,以保证点击事件可路由回 handle_action
    /// (overlay 由 SettingsView 渲染会丢失 view chain)。
    fn build_modal_element(&self, appearance: &Appearance) -> Option<Box<dyn Element>> {
        use crate::ui_components::dialog::{Dialog, dialog_styles};
        if self.conflict_visible {
            let description_text = if self.conflict_local_version == self.conflict_remote_version {
                crate::t!("settings-cloud-sync-conflict-description-equal")
            } else {
                crate::t!(
                    "settings-cloud-sync-conflict-description",
                    remote = self.conflict_remote_version.to_string(),
                    local = self.conflict_local_version.to_string()
                )
            };

            let force_button = Container::new(
                appearance
                    .ui_builder()
                    .button(ButtonVariant::Warn, self.conflict_force_mouse.clone())
                    .with_style(UiComponentStyles {
                        font_size: Some(appearance.ui_font_body()),
                        padding: Some(Coords::uniform(BUTTON_PADDING)),
                        ..Default::default()
                    })
                    .with_text_label(crate::t!("settings-cloud-sync-force-upload"))
                    .build()
                    .on_click({
                        let platform = self.conflict_platform;
                        move |ctx, _, _| {
                            ctx.dispatch_typed_action(CloudSyncPageAction::ForceUpload {
                                platform,
                            });
                        }
                    })
                    .finish(),
            )
            .with_margin_left(12.)
            .finish();

            let cancel_button = appearance
                .ui_builder()
                .button(ButtonVariant::Secondary, self.conflict_cancel_mouse.clone())
                .with_style(UiComponentStyles {
                    font_size: Some(appearance.ui_font_body()),
                    padding: Some(Coords::uniform(BUTTON_PADDING)),
                    ..Default::default()
                })
                .with_text_label(crate::t!("common-cancel"))
                .build()
                .on_click(|ctx, _, _| {
                    ctx.dispatch_typed_action(CloudSyncPageAction::CancelConflict);
                })
                .finish();

            let dialog = Dialog::new(
                crate::t!("settings-cloud-sync-conflict-title"),
                Some(description_text),
                dialog_styles(appearance),
            )
            .with_bottom_row_child(cancel_button)
            .with_bottom_row_child(force_button)
            .with_width(DIALOG_WIDTH)
            .build()
            .finish();

            return Some(
                Dismiss::new(dialog)
                    .prevent_interaction_with_other_elements()
                    .on_dismiss(|ctx, _app| {
                        ctx.dispatch_typed_action(CloudSyncPageAction::CancelConflict);
                    })
                    .finish(),
            );
        }

        if self.download_confirm_visible {
            let confirm_button = Container::new(
                appearance
                    .ui_builder()
                    .button(ButtonVariant::Accent, self.download_confirm_mouse.clone())
                    .with_style(UiComponentStyles {
                        font_size: Some(appearance.ui_font_body()),
                        padding: Some(Coords::uniform(BUTTON_PADDING)),
                        ..Default::default()
                    })
                    .with_text_label(crate::t!("settings-cloud-sync-download-confirm-button"))
                    .build()
                    .on_click({
                        let platform = self.download_confirm_platform;
                        move |ctx, _, _| {
                            ctx.dispatch_typed_action(CloudSyncPageAction::ConfirmDownload {
                                platform,
                            });
                        }
                    })
                    .finish(),
            )
            .with_margin_left(12.)
            .finish();

            let cancel_button = appearance
                .ui_builder()
                .button(
                    ButtonVariant::Secondary,
                    self.download_confirm_cancel_mouse.clone(),
                )
                .with_style(UiComponentStyles {
                    font_size: Some(appearance.ui_font_body()),
                    padding: Some(Coords::uniform(BUTTON_PADDING)),
                    ..Default::default()
                })
                .with_text_label(crate::t!("common-cancel"))
                .build()
                .on_click(|ctx, _, _| {
                    ctx.dispatch_typed_action(CloudSyncPageAction::CancelDownloadConfirm);
                })
                .finish();

            let dialog = Dialog::new(
                crate::t!("settings-cloud-sync-download-confirm-title"),
                Some(crate::t!(
                    "settings-cloud-sync-download-confirm-description"
                )),
                dialog_styles(appearance),
            )
            .with_bottom_row_child(cancel_button)
            .with_bottom_row_child(confirm_button)
            .with_width(DIALOG_WIDTH)
            .build()
            .finish();

            return Some(
                Dismiss::new(dialog)
                    .prevent_interaction_with_other_elements()
                    .on_dismiss(|ctx, _app| {
                        ctx.dispatch_typed_action(CloudSyncPageAction::CancelDownloadConfirm);
                    })
                    .finish(),
            );
        }

        if self.upload_confirm_visible {
            // 用 Accent(主题主色)而非 Warn(黄色警告色);Force Upload 才用 Warn
            let confirm_button = Container::new(
                appearance
                    .ui_builder()
                    .button(ButtonVariant::Accent, self.upload_confirm_mouse.clone())
                    .with_style(UiComponentStyles {
                        font_size: Some(appearance.ui_font_body()),
                        padding: Some(Coords::uniform(BUTTON_PADDING)),
                        ..Default::default()
                    })
                    .with_text_label(crate::t!("settings-cloud-sync-upload-confirm-button"))
                    .build()
                    .on_click({
                        let platform = self.upload_confirm_platform;
                        move |ctx, _, _| {
                            ctx.dispatch_typed_action(CloudSyncPageAction::ConfirmUpload {
                                platform,
                            });
                        }
                    })
                    .finish(),
            )
            .with_margin_left(12.)
            .finish();

            let cancel_button = appearance
                .ui_builder()
                .button(
                    ButtonVariant::Secondary,
                    self.upload_confirm_cancel_mouse.clone(),
                )
                .with_style(UiComponentStyles {
                    font_size: Some(appearance.ui_font_body()),
                    padding: Some(Coords::uniform(BUTTON_PADDING)),
                    ..Default::default()
                })
                .with_text_label(crate::t!("common-cancel"))
                .build()
                .on_click(|ctx, _, _| {
                    ctx.dispatch_typed_action(CloudSyncPageAction::CancelUploadConfirm);
                })
                .finish();

            let dialog = Dialog::new(
                crate::t!("settings-cloud-sync-upload-confirm-title"),
                Some(crate::t!("settings-cloud-sync-upload-confirm-description")),
                dialog_styles(appearance),
            )
            .with_bottom_row_child(cancel_button)
            .with_bottom_row_child(confirm_button)
            .with_width(DIALOG_WIDTH)
            .build()
            .finish();

            return Some(
                Dismiss::new(dialog)
                    .prevent_interaction_with_other_elements()
                    .on_dismiss(|ctx, _app| {
                        ctx.dispatch_typed_action(CloudSyncPageAction::CancelUploadConfirm);
                    })
                    .finish(),
            );
        }

        None
    }

    /// 刷新同步状态缓存
    fn refresh_sync_cache(&mut self) {
        self.cached_version = with_conn(|c| Ok(SyncMetaRepository::get_sync_version(c)?))
            .map(|v| v.to_string())
            .unwrap_or_else(|_| crate::t!("settings-cloud-sync-na"));
        self.cached_last_sync_time = with_conn(|c| Ok(SyncMetaRepository::get_last_sync_time(c)?))
            .unwrap_or_else(|e| {
                log::debug!("Failed to get last sync time: {e}");
                crate::t!("settings-cloud-sync-never")
            });
        self.cached_last_sync_platform =
            with_conn(|c| Ok(SyncMetaRepository::get_last_sync_platform(c)?)).unwrap_or_else(|e| {
                log::debug!("Failed to get last sync platform: {e}");
                crate::t!("settings-cloud-sync-na")
            });
    }

    /// 启动上传同步。token 由调用方在弹窗打开时捕获,保证与 platform 配对。
    fn spawn_upload(&mut self, platform: SyncPlatform, token: String, ctx: &mut ViewContext<Self>) {
        if token.is_empty() {
            self.sync_state = SyncState::Failed {
                message: missing_token_message(platform),
            };
            ctx.notify();
            return;
        }

        // 把当前 token 保存为 conflict_token,若上传返回 Conflict → Force Upload 重试时复用
        self.conflict_token = token.clone();

        self.sync_state = SyncState::Syncing {
            platform,
            direction: SyncDirection::Upload,
        };
        ctx.notify();

        let drive = drive_config(ctx, platform, &token);
        let spawn_token = token;
        ctx.spawn(
            async move {
                let _turn = SYNC_TURN.lock().await;
                let engine = sync_engine(drive).await?;
                let provider = ssh_profiles_provider();
                let version_store = DbVersionStore;
                engine
                    .upload(platform, &spawn_token, &[&provider], &version_store)
                    .await
                    .map_err(|e| localize_sync_error(&e))
            },
            move |view, result, ctx| {
                view.handle_action(
                    &CloudSyncPageAction::SyncComplete {
                        platform,
                        direction: SyncDirection::Upload,
                        result,
                    },
                    ctx,
                );
            },
        );
    }

    /// 启动下载同步。token 由调用方在弹窗打开时捕获。
    fn spawn_download(
        &mut self,
        platform: SyncPlatform,
        spawn_token: String,
        ctx: &mut ViewContext<Self>,
    ) {
        let token = spawn_token;
        if token.is_empty() {
            self.sync_state = SyncState::Failed {
                message: missing_token_message(platform),
            };
            ctx.notify();
            return;
        }

        self.sync_state = SyncState::Syncing {
            platform,
            direction: SyncDirection::Download,
        };
        ctx.notify();

        let drive = drive_config(ctx, platform, &token);
        ctx.spawn(
            async move {
                let _turn = SYNC_TURN.lock().await;
                let engine = sync_engine(drive).await?;
                let provider = ssh_profiles_provider();
                let version_store = DbVersionStore;
                engine
                    .download(platform, &token, &[&provider], &version_store)
                    .await
                    .map_err(|e| localize_sync_error(&e))
            },
            move |view, result, ctx| {
                view.handle_action(
                    &CloudSyncPageAction::SyncComplete {
                        platform,
                        direction: SyncDirection::Download,
                        result,
                    },
                    ctx,
                );
            },
        );
    }

    /// 启动强制上传同步（覆盖远程）。token 来自冲突弹出时的快照。
    fn spawn_force_upload(
        &mut self,
        platform: SyncPlatform,
        token: String,
        ctx: &mut ViewContext<Self>,
    ) {
        if token.is_empty() {
            self.sync_state = SyncState::Failed {
                message: missing_token_message(platform),
            };
            ctx.notify();
            return;
        }

        self.sync_state = SyncState::Syncing {
            platform,
            direction: SyncDirection::Upload,
        };
        ctx.notify();

        let drive = drive_config(ctx, platform, &token);
        ctx.spawn(
            async move {
                let _turn = SYNC_TURN.lock().await;
                let engine = sync_engine(drive).await?;
                let provider = ssh_profiles_provider();
                let version_store = DbVersionStore;
                engine
                    .force_upload(platform, &token, &[&provider], &version_store)
                    .await
                    .map_err(|e| localize_sync_error(&e))
            },
            move |view, result, ctx| {
                view.handle_action(
                    &CloudSyncPageAction::SyncComplete {
                        platform,
                        direction: SyncDirection::Upload,
                        result,
                    },
                    ctx,
                );
            },
        );
    }

    /// A change of the SSH profiles starts the automatic upload, unless it is the change a
    /// download just made.
    fn handle_ssh_profiles_changed(
        &mut self,
        event: &SshProfilesEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            // The hosts' memory files are synced with the profiles.
            SshProfilesEvent::Changed | SshProfilesEvent::MemoryChanged => {
                if self.suppress_auto_upload > 0 {
                    self.suppress_auto_upload -= 1;
                    return;
                }
                self.spawn_auto_upload(ctx);
            }
            // The recent profiles and the folded groups belong to this machine.
            SshProfilesEvent::StateChanged => {}
        }
    }

    /// Brings this device up to date when the automatic sync starts, at startup and when it is
    /// turned on: what another device uploaded is downloaded, then what changed here while
    /// nothing was synced, such as without a network, is uploaded.
    fn start_auto_sync(&mut self, ctx: &mut ViewContext<Self>) {
        if !*CloudSyncSettings::as_ref(ctx).auto_sync.value() {
            return;
        }
        let platform = CloudSyncSettings::as_ref(ctx)
            .sync_platform
            .value()
            .to_sync_platform();
        let token = current_token(ctx);
        if token.is_empty() {
            return;
        }
        let drive = drive_config(ctx, platform, &token);
        // 预先保存 conflict_token，与 spawn_download 模式一致
        self.conflict_token = token.clone();
        // 设置 Syncing 状态，让 is_syncing 守卫生效，防止并发同步
        self.sync_state = SyncState::Syncing {
            platform,
            direction: SyncDirection::Download,
        };
        ctx.spawn(
            async move {
                let _turn = SYNC_TURN.lock().await;
                let engine = sync_engine(drive).await?;
                let provider = ssh_profiles_provider();
                let downloaded = engine
                    .download_unless_changed(platform, &token, &[&provider], &DbVersionStore)
                    .await;
                match downloaded {
                    Ok(result) => Ok(Some(result)),
                    Err(SyncEngineError::NothingStored) => Ok(None),
                    Err(e) => Err(localize_sync_error(&e)),
                }
            },
            move |view, result, ctx| match result {
                Ok(None | Some(SyncResult::AlreadyUpToDate { .. })) => {
                    view.sync_state = SyncState::Idle;
                    view.conflict_token.clear();
                    view.spawn_auto_upload(ctx);
                    ctx.notify();
                }
                Ok(Some(result)) => view.handle_action(
                    &CloudSyncPageAction::SyncComplete {
                        platform,
                        direction: SyncDirection::Download,
                        result: Ok(result),
                    },
                    ctx,
                ),
                Err(e) => {
                    log::warn!("Auto sync download failed: {e}");
                    view.handle_action(
                        &CloudSyncPageAction::SyncComplete {
                            platform,
                            direction: SyncDirection::Download,
                            result: Err(e),
                        },
                        ctx,
                    );
                }
            },
        );
    }

    /// 防抖自动上传：2 秒延迟后执行
    fn spawn_auto_upload(&mut self, ctx: &mut ViewContext<Self>) {
        let auto_sync_enabled = *CloudSyncSettings::as_ref(ctx).auto_sync.value();
        if !auto_sync_enabled {
            return;
        }
        let is_syncing = matches!(
            self.sync_state,
            SyncState::Syncing { .. } | SyncState::Validating
        );
        if is_syncing {
            return;
        }

        let platform = CloudSyncSettings::as_ref(ctx)
            .sync_platform
            .value()
            .to_sync_platform();
        let token = current_token(ctx);
        if token.is_empty() {
            return;
        }

        // 预先保存 conflict_token，若上传返回 Conflict → Force Upload 时复用
        // （与 spawn_upload 保持一致，遵循 PR #161 review 确立的 token 快照模式）
        self.conflict_token = token.clone();

        // 注意：不在防抖等待期设置 Syncing 状态，避免 2 秒延迟期间阻止手动同步操作
        let drive = drive_config(ctx, platform, &token);
        let spawn_token = token;
        ctx.spawn(
            async move {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let _turn = SYNC_TURN.lock().await;
                let engine = sync_engine(drive).await?;
                let provider = ssh_profiles_provider();
                let version_store = DbVersionStore;
                engine
                    .upload(platform, &spawn_token, &[&provider], &version_store)
                    .await
                    .map_err(|e| localize_sync_error(&e))
            },
            move |view, result, ctx| {
                // 上传完成后设置最终状态（成功/冲突/失败由 SyncComplete 统一处理）
                view.handle_action(
                    &CloudSyncPageAction::SyncComplete {
                        platform,
                        direction: SyncDirection::Upload,
                        result,
                    },
                    ctx,
                );
            },
        );
    }
}

impl Entity for CloudSyncPageView {
    type Event = SettingsPageEvent;
}

impl TypedActionView for CloudSyncPageView {
    type Action = CloudSyncPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            CloudSyncPageAction::SetPlatform(platform) => {
                let platform = *platform;
                self.sync_state = SyncState::Idle;
                CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
                    let _ = settings.sync_platform.set_value(platform, ctx);
                });
                load_token_from_store(self, ctx);
                ctx.notify();
            }
            CloudSyncPageAction::SaveToken => {
                let value = self.token_editor.as_ref(ctx).buffer_text(ctx);
                let platform_setting = *CloudSyncSettings::as_ref(ctx).sync_platform.value();
                let platform = platform_setting.to_sync_platform();
                if value.is_empty() || platform == SyncPlatform::DriveStorage {
                    ctx.notify();
                    return;
                }
                self.sync_state = SyncState::Validating;
                ctx.notify();

                // 派发时捕获 platform + token,避免异步期间用户切平台导致写错 keychain key
                let token = value.clone();
                let captured_token = token.clone();
                ctx.spawn(
                    async move {
                        let client = GistClient::new(client_builder());
                        client
                            .validate_token(platform, &token)
                            .await
                            .map_err(|e| localize_gist_error(&e))
                    },
                    move |view, result, ctx| {
                        view.handle_action(
                            &CloudSyncPageAction::TokenValidated {
                                platform_setting,
                                token: captured_token.clone(),
                                result,
                            },
                            ctx,
                        );
                    },
                );
            }
            CloudSyncPageAction::TokenValidated {
                platform_setting,
                token,
                result,
            } => {
                let current_platform = *CloudSyncSettings::as_ref(ctx).sync_platform.value();
                match result {
                    Ok(username) => {
                        let username = username.clone();
                        // 用派发时捕获的 platform / token 写 keychain,而非当前 context
                        let key = token_key(platform_setting.to_sync_platform());
                        CloudSyncTokenStore::handle(ctx).update(
                            ctx,
                            |store: &mut CloudSyncTokenStore, ctx| {
                                store.set(key, token.clone(), ctx);
                            },
                        );
                        // 只有当前显示的平台与被验证的平台一致时,才更新 UI 状态;
                        // 否则用户已切到别的平台,验证结果不应覆盖当前 UI
                        if *platform_setting == current_platform {
                            self.has_valid_token = true;
                            self.sync_state = SyncState::TokenValid { username };
                        }
                    }
                    Err(e) => {
                        if *platform_setting == current_platform {
                            self.has_valid_token = false;
                            self.sync_state = SyncState::Failed { message: e.clone() };
                        }
                    }
                }
                ctx.notify();
            }
            CloudSyncPageAction::ClearToken => {
                let platform = *CloudSyncSettings::as_ref(ctx).sync_platform.value();
                if platform == SyncPlatformSetting::DriveStorage {
                    return;
                }
                let key = token_key(platform.to_sync_platform());
                CloudSyncTokenStore::handle(ctx).update(
                    ctx,
                    |store: &mut CloudSyncTokenStore, ctx| {
                        store.set(key, String::new(), ctx);
                    },
                );
                self.token_editor.update(ctx, |editor, ctx| {
                    editor.set_buffer_text("", ctx);
                });
                self.has_valid_token = false;
                ctx.notify();
            }
            CloudSyncPageAction::Upload => {
                let platform = CloudSyncSettings::as_ref(ctx)
                    .sync_platform
                    .value()
                    .to_sync_platform();
                let token = current_token(ctx);
                // 早返回:token 为空时直接置 Failed,不弹只能失败的确认框 (PR #161 三轮 review)
                if token.is_empty() {
                    self.sync_state = SyncState::Failed {
                        message: missing_token_message(platform),
                    };
                    ctx.notify();
                    return;
                }
                // 上传具备覆盖云端历史的破坏性,与下载对称弹出二次确认。
                // 在弹窗打开时立刻捕获 token 快照,避免确认期间用户切平台 / ClearToken 导致
                // spawn_upload 用错凭据 (PR #161 二轮 review)
                self.upload_confirm_visible = true;
                self.upload_confirm_platform = platform;
                self.upload_confirm_token = token;
                ctx.notify();
            }
            CloudSyncPageAction::Download => {
                let platform = CloudSyncSettings::as_ref(ctx)
                    .sync_platform
                    .value()
                    .to_sync_platform();
                let token = current_token(ctx);
                if token.is_empty() {
                    self.sync_state = SyncState::Failed {
                        message: missing_token_message(platform),
                    };
                    ctx.notify();
                    return;
                }
                self.download_confirm_visible = true;
                self.download_confirm_platform = platform;
                self.download_confirm_token = token;
                ctx.notify();
            }
            CloudSyncPageAction::SyncComplete {
                platform,
                direction,
                result,
            } => {
                let platform = *platform;
                let direction = *direction;
                match result {
                    Ok(SyncResult::Success { version, .. }) => {
                        self.sync_state = SyncState::Success {
                            platform,
                            direction,
                            version: *version,
                        };
                        // 非冲突结局:清掉 conflict_token,避免 PAT 长期驻留在 view 内存
                        self.conflict_token.clear();
                        if direction == SyncDirection::Download {
                            let changed = SshProfiles::handle(ctx)
                                .update(ctx, |profiles, ctx| profiles.reload(ctx));
                            self.suppress_auto_upload = u8::from(changed);
                        }
                    }
                    Ok(SyncResult::Conflict {
                        local_version,
                        remote_version,
                    }) => {
                        self.sync_state = SyncState::Conflict {
                            local_version: *local_version,
                            remote_version: *remote_version,
                            platform,
                        };
                        self.conflict_visible = true;
                        self.conflict_local_version = *local_version;
                        self.conflict_remote_version = *remote_version;
                        self.conflict_platform = platform;
                        // 进入 Conflict 时刷新 conflict_token,避免后续 Force Upload 用空 token:
                        // - 首次冲突:spawn_upload 已把 token 写入 conflict_token,这里再次覆盖也无害
                        // - force_upload 又返回 Conflict:之前 mem::take 已清空 conflict_token,
                        //   必须根据冲突所属 platform 重新捕获(而不是当前 dropdown 平台,
                        //   用户可能在冲突期间切换;PR #161 四轮 review)
                        if self.conflict_token.is_empty() {
                            self.conflict_token = token_for_platform(ctx, platform);
                        }
                    }
                    Ok(SyncResult::AlreadyUpToDate { version }) => {
                        self.sync_state = SyncState::AlreadyUpToDate { version: *version };
                        self.conflict_token.clear();
                    }
                    Err(e) => {
                        self.sync_state = SyncState::Failed { message: e.clone() };
                        self.conflict_token.clear();
                    }
                }
                self.refresh_sync_cache();
                ctx.notify();
            }
            CloudSyncPageAction::ForceUpload { platform } => {
                let platform = *platform;
                let token = std::mem::take(&mut self.conflict_token);
                self.conflict_visible = false;
                self.spawn_force_upload(platform, token, ctx);
            }
            CloudSyncPageAction::CancelConflict => {
                self.conflict_visible = false;
                self.sync_state = SyncState::Idle;
                // 与 CancelUploadConfirm / CancelDownloadConfirm 保持对称,清掉残留 PAT
                self.conflict_token.clear();
                ctx.notify();
            }
            CloudSyncPageAction::ConfirmDownload { platform } => {
                let platform = *platform;
                let token = std::mem::take(&mut self.download_confirm_token);
                self.download_confirm_visible = false;
                ctx.notify();
                self.spawn_download(platform, token, ctx);
            }
            CloudSyncPageAction::CancelDownloadConfirm => {
                self.download_confirm_visible = false;
                self.download_confirm_token.clear();
                ctx.notify();
            }
            CloudSyncPageAction::ConfirmUpload { platform } => {
                let platform = *platform;
                let token = std::mem::take(&mut self.upload_confirm_token);
                self.upload_confirm_visible = false;
                ctx.notify();
                self.spawn_upload(platform, token, ctx);
            }
            CloudSyncPageAction::CancelUploadConfirm => {
                self.upload_confirm_visible = false;
                self.upload_confirm_token.clear();
                ctx.notify();
            }
            CloudSyncPageAction::ToggleAutoSync => {
                let current = *CloudSyncSettings::as_ref(ctx).auto_sync.value();
                CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
                    let _ = settings.auto_sync.set_value(!current, ctx);
                });
                let is_syncing = matches!(
                    self.sync_state,
                    SyncState::Syncing { .. } | SyncState::Validating
                );
                if !is_syncing {
                    self.start_auto_sync(ctx);
                }
                ctx.notify();
            }
            CloudSyncPageAction::ToggleDriveSync => {
                let current = *CloudSyncSettings::as_ref(ctx).drive_sync_enabled.value();
                if current {
                    CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
                        let _ = settings.drive_sync_enabled.set_value(false, ctx);
                    });
                    disable_drive_sync(ctx);
                    self.drive_test_state = None;
                    ctx.notify();
                    return;
                }
                save_drive_settings(self, ctx);
                let config = DriveSyncConfig::from_app(ctx);
                if config.passphrase.is_empty() {
                    self.drive_test_state = Some(Err(crate::t!(
                        "settings-drive-sync-error-missing-passphrase"
                    )));
                    ctx.notify();
                    return;
                }
                self.drive_test_state = Some(Ok(crate::t!("settings-drive-sync-testing")));
                ctx.spawn(async move { config.open().await }, |view, result, ctx| {
                    match result {
                        Ok(client) => {
                            CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
                                let _ = settings.drive_sync_enabled.set_value(true, ctx);
                            });
                            enable_drive_sync(client, ctx);
                            view.drive_test_state =
                                Some(Ok(crate::t!("settings-drive-sync-test-success")));
                        }
                        Err(e) => {
                            CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
                                let _ = settings.drive_sync_enabled.set_value(false, ctx);
                            });
                            view.drive_test_state = Some(Err(crate::t!(
                                "settings-drive-sync-test-failure",
                                detail = e
                            )));
                        }
                    }
                    ctx.notify();
                });
                ctx.notify();
            }
            CloudSyncPageAction::SetDriveGistPlatform(platform) => {
                let platform = *platform;
                CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
                    let _ = settings.drive_sync_gist_platform.set_value(platform, ctx);
                });
                self.drive_gist_dropdown.update(ctx, |dropdown, ctx| {
                    dropdown.set_selected_by_name(platform.label(), ctx);
                });
                ctx.notify();
            }
            CloudSyncPageAction::SetDriveBackend(backend) => {
                let backend = *backend;
                CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
                    let _ = settings.drive_sync_backend.set_value(backend, ctx);
                });
                self.drive_backend_dropdown.update(ctx, |dropdown, ctx| {
                    dropdown.set_selected_by_name(backend.label(), ctx);
                });
                self.drive_test_state = None;
                ctx.notify();
            }
            CloudSyncPageAction::SaveDriveSettings => {
                save_drive_settings(self, ctx);
                self.drive_test_state = Some(Ok(crate::t!("settings-drive-sync-secrets-saved")));
                ctx.notify();
            }
            CloudSyncPageAction::TestDriveConnection => {
                save_drive_settings(self, ctx);
                let config = DriveSyncConfig::from_app(ctx);
                if config.passphrase.is_empty() {
                    self.drive_test_state = Some(Err(crate::t!(
                        "settings-drive-sync-error-missing-passphrase"
                    )));
                    ctx.notify();
                    return;
                }
                self.drive_test_state = Some(Ok(crate::t!("settings-drive-sync-testing")));
                ctx.spawn(
                    async move {
                        config
                            .open()
                            .await
                            .map(|_| crate::t!("settings-drive-sync-test-success"))
                    },
                    |view, result, ctx| {
                        view.handle_action(
                            &CloudSyncPageAction::DriveConnectionTested { result },
                            ctx,
                        );
                    },
                );
                ctx.notify();
            }
            CloudSyncPageAction::DriveConnectionTested { result } => {
                self.drive_test_state = Some(result.clone());
                ctx.notify();
            }
            CloudSyncPageAction::ToggleDriveS3PathStyle => {
                let current = *CloudSyncSettings::as_ref(ctx)
                    .drive_sync_s3_path_style
                    .value();
                CloudSyncSettings::handle(ctx).update(ctx, |settings, ctx| {
                    let _ = settings.drive_sync_s3_path_style.set_value(!current, ctx);
                });
                ctx.notify();
            }
        }
    }
}

impl View for CloudSyncPageView {
    fn ui_name() -> &'static str {
        "CloudSyncPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

impl SettingsPageMeta for CloudSyncPageView {
    fn section() -> SettingsSection {
        SettingsSection::CloudSync
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page
            .index_shown_text(self, &Self::section().to_string(), query, ctx);
        self.page.update_filter(query, ctx)
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id);
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

#[derive(Default)]
struct CloudSyncPageWidget;

impl SettingsWidget for CloudSyncPageWidget {
    type View = CloudSyncPageView;

    fn search_terms(&self) -> &str {
        "cloud sync gist github gitee backup token upload download drive s3 webdav storage passphrase"
    }

    fn render(
        &self,
        view: &CloudSyncPageView,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();

        // 同步范围说明 — 放在页面顶部,作为首要提示
        let mut content = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_child(super::settings_page::render_settings_info_banner(
                &crate::t!("settings-cloud-sync-scope-note"),
                None,
                appearance,
            ));

        content.add_child(
            Container::new(
                Text::new(
                    crate::t!("settings-cloud-sync-description"),
                    appearance.ui_font_family(),
                    appearance.ui_font_body(),
                )
                .with_color(theme.nonactive_ui_text_color().into())
                .finish(),
            )
            .with_margin_top(8.)
            .finish(),
        );

        // 平台选择 Dropdown
        let dropdown_element = warpui::elements::ChildView::new(&view.platform_dropdown).finish();
        content.add_child(render_body_item::<CloudSyncPageAction>(
            crate::t!("settings-cloud-sync-platform-label"),
            None::<AdditionalInfo<CloudSyncPageAction>>,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            dropdown_element,
            Some(crate::t!("settings-cloud-sync-platform-description")),
        ));

        // Token 编辑器 — 使用 text_input 组件获得一致的边框和布局约束
        let editor_element = appearance
            .ui_builder()
            .text_input(view.token_editor.clone())
            .with_style(UiComponentStyles::default().set_width(INPUT_AREA_MAX_WIDTH - 120.0))
            .build()
            .finish();
        let is_validating = matches!(view.sync_state, SyncState::Validating);
        let save_label = if is_validating {
            crate::t!("settings-cloud-sync-validating")
        } else {
            crate::t!("common-save")
        };
        let save_button = Container::new({
            let mut btn = appearance
                .ui_builder()
                .button(ButtonVariant::Accent, view.save_state.clone())
                .with_style(UiComponentStyles {
                    font_size: Some(appearance.ui_font_body()),
                    padding: Some(Coords::uniform(BUTTON_PADDING)),
                    ..Default::default()
                })
                .with_text_label(save_label)
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(CloudSyncPageAction::SaveToken);
                });
            if is_validating {
                btn = btn.disable();
            }
            btn.finish()
        })
        .with_margin_left(8.)
        .finish();
        let clear_button = Container::new(
            appearance
                .ui_builder()
                .button(ButtonVariant::Text, view.clear_state.clone())
                .with_style(UiComponentStyles {
                    font_size: Some(appearance.ui_font_body()),
                    padding: Some(Coords::uniform(BUTTON_PADDING)),
                    ..Default::default()
                })
                .with_text_label(crate::t!("settings-cloud-sync-clear"))
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(CloudSyncPageAction::ClearToken);
                })
                .finish(),
        )
        .with_margin_left(8.)
        .finish();

        let input_area = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(editor_element)
            .with_child(save_button)
            .with_child(clear_button)
            .finish();

        if *CloudSyncSettings::as_ref(_app).sync_platform.value()
            == SyncPlatformSetting::DriveStorage
        {
            content.add_child(
                Container::new(
                    Text::new(
                        crate::t!("settings-cloud-sync-drive-storage-note"),
                        appearance.ui_font_family(),
                        appearance.ui_font_body(),
                    )
                    .with_color(theme.nonactive_ui_text_color().into())
                    .finish(),
                )
                .with_margin_bottom(12.)
                .finish(),
            );
        } else {
            content.add_child(render_body_item::<CloudSyncPageAction>(
                crate::t!("settings-cloud-sync-token-label"),
                None::<AdditionalInfo<CloudSyncPageAction>>,
                LocalOnlyIconState::Hidden,
                ToggleState::Enabled,
                appearance,
                input_area,
                Some(crate::t!("settings-cloud-sync-token-description")),
            ));
        }

        // 自动同步开关
        let auto_sync_enabled = *CloudSyncSettings::as_ref(_app).auto_sync.value();
        let auto_sync_switch = appearance
            .ui_builder()
            .switch(view.auto_sync_switch.clone())
            .check(auto_sync_enabled)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(CloudSyncPageAction::ToggleAutoSync);
            })
            .finish();
        content.add_child(render_body_item::<CloudSyncPageAction>(
            crate::t!("settings-cloud-sync-auto-sync-label"),
            None::<AdditionalInfo<CloudSyncPageAction>>,
            LocalOnlyIconState::Hidden,
            if view.has_valid_token {
                ToggleState::Enabled
            } else {
                ToggleState::Disabled
            },
            appearance,
            auto_sync_switch,
            Some(crate::t!("settings-cloud-sync-auto-sync-description")),
        ));

        // Drive sync through the user's own storage.
        let drive_enabled = *CloudSyncSettings::as_ref(_app).drive_sync_enabled.value();
        let drive_backend = *CloudSyncSettings::as_ref(_app).drive_sync_backend.value();
        content.add_child(
            Container::new(super::settings_page::render_sub_header(
                appearance,
                crate::t!("settings-drive-sync-title"),
                None,
            ))
            .with_margin_top(16.)
            .finish(),
        );
        content.add_child(
            Container::new(
                Text::new(
                    crate::t!("settings-drive-sync-description"),
                    appearance.ui_font_family(),
                    appearance.ui_font_body(),
                )
                .with_color(theme.nonactive_ui_text_color().into())
                .finish(),
            )
            .with_margin_top(4.)
            .with_margin_bottom(12.)
            .finish(),
        );

        let drive_switch = appearance
            .ui_builder()
            .switch(view.drive_switch.clone())
            .check(drive_enabled)
            .build()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(CloudSyncPageAction::ToggleDriveSync);
            })
            .finish();
        content.add_child(render_body_item::<CloudSyncPageAction>(
            crate::t!("settings-drive-sync-enable-label"),
            None::<AdditionalInfo<CloudSyncPageAction>>,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            drive_switch,
            Some(crate::t!("settings-drive-sync-enable-description")),
        ));

        let backend_element =
            warpui::elements::ChildView::new(&view.drive_backend_dropdown).finish();
        content.add_child(render_body_item::<CloudSyncPageAction>(
            crate::t!("settings-drive-sync-backend-label"),
            None::<AdditionalInfo<CloudSyncPageAction>>,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            backend_element,
            Some(crate::t!("settings-drive-sync-backend-description")),
        ));

        let drive_input = |editor: &ViewHandle<EditorView>| -> Box<dyn Element> {
            appearance
                .ui_builder()
                .text_input(editor.clone())
                .with_style(UiComponentStyles::default().set_width(INPUT_AREA_MAX_WIDTH))
                .build()
                .finish()
        };

        let drive_field = |content: &mut Flex,
                           label: &str,
                           description: &str,
                           editor: &ViewHandle<EditorView>| {
            content.add_child(render_body_item::<CloudSyncPageAction>(
                label.to_string(),
                None::<AdditionalInfo<CloudSyncPageAction>>,
                LocalOnlyIconState::Hidden,
                ToggleState::Enabled,
                appearance,
                drive_input(editor),
                Some(description.to_string()),
            ));
        };

        match drive_backend {
            DriveSyncBackend::S3 => {
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-s3-endpoint-label"),
                    &crate::t!("settings-drive-sync-s3-endpoint-description"),
                    &view.drive_s3_endpoint_editor,
                );
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-s3-region-label"),
                    &crate::t!("settings-drive-sync-s3-region-description"),
                    &view.drive_s3_region_editor,
                );
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-s3-bucket-label"),
                    &crate::t!("settings-drive-sync-s3-bucket-description"),
                    &view.drive_s3_bucket_editor,
                );
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-s3-prefix-label"),
                    &crate::t!("settings-drive-sync-s3-prefix-description"),
                    &view.drive_s3_prefix_editor,
                );
                let path_style = *CloudSyncSettings::as_ref(_app)
                    .drive_sync_s3_path_style
                    .value();
                let path_style_switch = appearance
                    .ui_builder()
                    .switch(view.drive_s3_path_style_switch.clone())
                    .check(path_style)
                    .build()
                    .on_click(|ctx, _, _| {
                        ctx.dispatch_typed_action(CloudSyncPageAction::ToggleDriveS3PathStyle);
                    })
                    .finish();
                content.add_child(render_body_item::<CloudSyncPageAction>(
                    crate::t!("settings-drive-sync-s3-path-style-label"),
                    None::<AdditionalInfo<CloudSyncPageAction>>,
                    LocalOnlyIconState::Hidden,
                    ToggleState::Enabled,
                    appearance,
                    path_style_switch,
                    Some(crate::t!("settings-drive-sync-s3-path-style-description")),
                ));
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-s3-access-key-id-label"),
                    "",
                    &view.drive_s3_access_key_editor,
                );
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-s3-secret-key-label"),
                    &crate::t!("settings-drive-sync-s3-secret-key-description"),
                    &view.drive_s3_secret_key_editor,
                );
            }
            DriveSyncBackend::WebDav => {
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-webdav-url-label"),
                    &crate::t!("settings-drive-sync-webdav-url-description"),
                    &view.drive_webdav_url_editor,
                );
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-webdav-username-label"),
                    "",
                    &view.drive_webdav_username_editor,
                );
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-webdav-password-label"),
                    &crate::t!("settings-drive-sync-webdav-password-description"),
                    &view.drive_webdav_password_editor,
                );
            }
            DriveSyncBackend::Gist => {
                let platform_element =
                    warpui::elements::ChildView::new(&view.drive_gist_dropdown).finish();
                content.add_child(render_body_item::<CloudSyncPageAction>(
                    crate::t!("settings-drive-sync-gist-platform-label"),
                    None::<AdditionalInfo<CloudSyncPageAction>>,
                    LocalOnlyIconState::Hidden,
                    ToggleState::Enabled,
                    appearance,
                    platform_element,
                    Some(crate::t!("settings-drive-sync-gist-platform-description")),
                ));
                drive_field(
                    &mut content,
                    &crate::t!("settings-drive-sync-gist-token-label"),
                    &crate::t!("settings-drive-sync-gist-token-description"),
                    &view.drive_gist_token_editor,
                );
            }
        }

        drive_field(
            &mut content,
            &crate::t!("settings-drive-sync-passphrase-label"),
            &crate::t!("settings-drive-sync-passphrase-description"),
            &view.drive_passphrase_editor,
        );

        let save_drive_button = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, view.drive_save_mouse.clone())
            .with_style(UiComponentStyles {
                font_size: Some(appearance.ui_font_body()),
                padding: Some(Coords::uniform(BUTTON_PADDING)),
                ..Default::default()
            })
            .with_text_label(crate::t!("settings-drive-sync-save-secrets"))
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(CloudSyncPageAction::SaveDriveSettings);
            })
            .finish();
        let test_drive_button = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, view.drive_test_mouse.clone())
            .with_style(UiComponentStyles {
                font_size: Some(appearance.ui_font_body()),
                padding: Some(Coords::uniform(BUTTON_PADDING)),
                ..Default::default()
            })
            .with_text_label(crate::t!("settings-drive-sync-test"))
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(CloudSyncPageAction::TestDriveConnection);
            })
            .finish();
        content.add_child(
            Container::new(
                Flex::row()
                    .with_child(save_drive_button)
                    .with_child(
                        Container::new(test_drive_button)
                            .with_margin_left(8.)
                            .finish(),
                    )
                    .finish(),
            )
            .with_margin_top(8.)
            .finish(),
        );
        if let Some(result) = &view.drive_test_state {
            let (text, color) = match result {
                Ok(message) => (message.clone(), theme.accent().into_solid()),
                Err(message) => (
                    crate::t!("settings-drive-sync-test-failure", detail = message.clone()),
                    theme.ui_error_color(),
                ),
            };
            content.add_child(
                Container::new(
                    Text::new(text, appearance.ui_font_family(), appearance.ui_font_body())
                        .with_color(color)
                        .finish(),
                )
                .with_margin_top(8.)
                .finish(),
            );
        }

        // 同步操作
        content.add_child(
            Container::new(super::settings_page::render_sub_header(
                appearance,
                crate::t!("settings-cloud-sync-operations-header"),
                None,
            ))
            .with_margin_top(12.)
            .finish(),
        );
        let is_syncing = matches!(
            view.sync_state,
            SyncState::Syncing { .. } | SyncState::Validating
        );
        let can_sync = view.has_valid_token && !is_syncing;

        let render_sync_button = |label: &str,
                                  mouse: &MouseStateHandle,
                                  action: CloudSyncPageAction,
                                  disabled: bool|
         -> Box<dyn Element> {
            let mut btn = appearance
                .ui_builder()
                .button(ButtonVariant::Secondary, mouse.clone())
                .with_style(UiComponentStyles {
                    font_size: Some(appearance.ui_font_body()),
                    padding: Some(Coords::uniform(BUTTON_PADDING)),
                    ..Default::default()
                })
                .with_text_label(label.to_string())
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(action.clone());
                });
            if disabled {
                btn = btn.disable();
            }
            btn.finish()
        };

        let upload_btn = render_sync_button(
            &crate::t!("settings-cloud-sync-upload-label"),
            &view.upload_mouse,
            CloudSyncPageAction::Upload,
            !can_sync,
        );
        let download_btn = render_sync_button(
            &crate::t!("settings-cloud-sync-download-label"),
            &view.download_mouse,
            CloudSyncPageAction::Download,
            !can_sync,
        );

        let buttons_row = Flex::row()
            .with_child(upload_btn)
            .with_child(Container::new(download_btn).with_margin_left(8.).finish())
            .finish();

        // 与下方版本信息列表保持 12px 间距,避免按钮贴着 本地版本 标签
        content.add_child(Container::new(buttons_row).with_margin_bottom(12.).finish());

        // 同步状态区域（使用缓存）
        let version = &view.cached_version;
        let last_sync_time = &view.cached_last_sync_time;
        let last_sync_platform = &view.cached_last_sync_platform;

        let info_color = theme.nonactive_ui_text_color();

        let version_text = Text::new(
            version.clone(),
            appearance.ui_font_family(),
            appearance.ui_font_body(),
        )
        .with_color(info_color.into())
        .finish();
        content.add_child(render_body_item::<CloudSyncPageAction>(
            crate::t!("settings-cloud-sync-local-version-label"),
            None::<AdditionalInfo<CloudSyncPageAction>>,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            version_text,
            None,
        ));

        let time_text = Text::new(
            last_sync_time.clone(),
            appearance.ui_font_family(),
            appearance.ui_font_body(),
        )
        .with_color(info_color.into())
        .finish();
        content.add_child(render_body_item::<CloudSyncPageAction>(
            crate::t!("settings-cloud-sync-last-time-label"),
            None::<AdditionalInfo<CloudSyncPageAction>>,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            time_text,
            None,
        ));

        let platform_text = Text::new(
            last_sync_platform.clone(),
            appearance.ui_font_family(),
            appearance.ui_font_body(),
        )
        .with_color(info_color.into())
        .finish();
        content.add_child(render_body_item::<CloudSyncPageAction>(
            crate::t!("settings-cloud-sync-last-platform-label"),
            None::<AdditionalInfo<CloudSyncPageAction>>,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            platform_text,
            None,
        ));

        // 同步操作状态（带颜色区分）
        let state_color: Option<pathfinder_color::ColorU> = match &view.sync_state {
            SyncState::Idle => None,
            SyncState::Validating => Some(theme.active_ui_text_color().into_solid()),
            SyncState::TokenValid { .. } => Some(theme.accent().into_solid()),
            SyncState::Success { .. } => Some(theme.accent().into_solid()),
            SyncState::AlreadyUpToDate { .. } => Some(theme.active_ui_text_color().into_solid()),
            SyncState::Failed { .. } => Some(theme.ui_error_color()),
            SyncState::Conflict { .. } => Some(theme.active_ui_text_color().into_solid()),
            SyncState::Syncing { .. } => Some(theme.active_ui_text_color().into_solid()),
        };

        let state_text = match &view.sync_state {
            SyncState::Idle => None,
            SyncState::Validating => Some(crate::t!("settings-cloud-sync-validating")),
            SyncState::TokenValid { username } => Some(crate::t!(
                "settings-cloud-sync-token-valid",
                username = username.clone()
            )),
            SyncState::Syncing {
                platform,
                direction,
            } => match direction {
                SyncDirection::Upload => Some(crate::t!(
                    "settings-cloud-sync-syncing-upload",
                    platform = platform.label().to_string()
                )),
                SyncDirection::Download => Some(crate::t!(
                    "settings-cloud-sync-syncing-download",
                    platform = platform.label().to_string()
                )),
            },
            SyncState::Success {
                platform,
                direction,
                version,
            } => match direction {
                SyncDirection::Upload => Some(crate::t!(
                    "settings-cloud-sync-success-upload",
                    platform = platform.label().to_string(),
                    version = (*version).to_string()
                )),
                SyncDirection::Download => Some(crate::t!(
                    "settings-cloud-sync-success-download",
                    platform = platform.label().to_string(),
                    version = (*version).to_string()
                )),
            },
            SyncState::AlreadyUpToDate { version } => Some(crate::t!(
                "settings-cloud-sync-already-up-to-date",
                version = (*version).to_string()
            )),
            SyncState::Failed { message } => Some(crate::t!(
                "settings-cloud-sync-failed",
                error = message.clone()
            )),
            SyncState::Conflict {
                local_version,
                remote_version,
                ..
            } => {
                let local = *local_version;
                let remote = *remote_version;
                if local == remote {
                    Some(crate::t!(
                        "settings-cloud-sync-conflict-status-equal",
                        local = local.to_string(),
                        remote = remote.to_string()
                    ))
                } else {
                    Some(crate::t!(
                        "settings-cloud-sync-conflict-status",
                        local = local.to_string(),
                        remote = remote.to_string()
                    ))
                }
            }
        };

        if let Some(text) = state_text {
            let color = state_color.unwrap_or_else(|| theme.nonactive_ui_text_color().into_solid());
            content.add_child(
                Container::new(
                    Text::new(text, appearance.ui_font_family(), appearance.ui_font_body())
                        .with_color(color)
                        .finish(),
                )
                .with_margin_top(8.)
                .finish(),
            );
        }

        // 冲突 / 下载确认 / 上传确认弹窗 — 在本 View 的 render 路径构造,
        // 用 Stack overlay child(WindowByPosition + Center)实现窗口居中,
        // 同时保证点击事件能路由回 CloudSyncPageView::handle_action。
        match view.build_modal_element(appearance) {
            Some(modal) => {
                let mut stack = Stack::new();
                stack.add_child(content.finish());
                stack.add_positioned_overlay_child(
                    modal,
                    OffsetPositioning::offset_from_parent(
                        vec2f(0., 0.),
                        ParentOffsetBounds::WindowByPosition,
                        ParentAnchor::Center,
                        ChildAnchor::Center,
                    ),
                );
                stack.finish()
            }
            _ => content.finish(),
        }
    }
}
