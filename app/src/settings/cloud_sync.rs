// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

use serde::{Deserialize, Serialize};
use settings::macros::define_settings_group;
use settings::{SupportedPlatforms, SyncToCloud};

/// 云同步平台选择
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    settings_value::SettingsValue,
)]
#[serde(rename_all = "snake_case")]
pub enum SyncPlatformSetting {
    #[default]
    GitHub,
    Gitee,
    /// The storage Drive sync is set up with. Not one for Drive's own gist.
    DriveStorage,
}

impl SyncPlatformSetting {
    /// 转换为 zap_ng_sync::SyncPlatform
    pub fn to_sync_platform(self) -> zap_ng_sync::SyncPlatform {
        match self {
            Self::GitHub => zap_ng_sync::SyncPlatform::GitHub,
            Self::Gitee => zap_ng_sync::SyncPlatform::Gitee,
            Self::DriveStorage => zap_ng_sync::SyncPlatform::DriveStorage,
        }
    }

    /// 获取显示名称
    pub fn label(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::Gitee => "Gitee",
            Self::DriveStorage => "Drive storage",
        }
    }
}

impl std::fmt::Display for SyncPlatformSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label())
    }
}

/// The storage ZapNG keeps Warp Drive in.
#[derive(
    Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DriveSyncBackend {
    #[default]
    #[serde(rename = "s3")]
    S3,
    #[serde(rename = "webdav")]
    WebDav,
    Gist,
}

impl DriveSyncBackend {
    pub fn label(self) -> &'static str {
        match self {
            Self::S3 => "S3",
            Self::WebDav => "WebDAV",
            Self::Gist => "Gist",
        }
    }

    pub fn storage_name(self) -> &'static str {
        match self {
            Self::S3 => "s3",
            Self::WebDav => "webdav",
            Self::Gist => "gist",
        }
    }
}

impl std::fmt::Display for DriveSyncBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label())
    }
}

impl settings_value::SettingsValue for DriveSyncBackend {
    fn to_file_value(&self) -> serde_json::Value {
        serde_json::Value::String(self.storage_name().to_string())
    }

    fn from_file_value(value: &serde_json::Value) -> Option<Self> {
        match value.as_str()? {
            "s3" => Some(Self::S3),
            "webdav" => Some(Self::WebDav),
            "gist" => Some(Self::Gist),
            _ => None,
        }
    }
}

define_settings_group!(CloudSyncSettings,
    settings: [
        sync_platform: SyncPlatform {
            type: SyncPlatformSetting,
            default: SyncPlatformSetting::GitHub,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "CloudSyncPlatform",
            toml_path: "cloud_sync.sync_platform",
            description: "Cloud sync platform",
        },
        auto_sync: AutoSync {
            type: bool,
            default: false,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "CloudSyncAutoSync",
            toml_path: "cloud_sync.auto_sync",
            description: "Auto sync on config change",
        },
        drive_sync_enabled: DriveSyncEnabled {
            type: bool,
            default: false,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncEnabled",
            toml_path: "cloud_sync.drive_sync.enabled",
            description: "Sync Warp Drive through the user's own storage",
        },
        drive_sync_backend: DriveSyncBackendSetting {
            type: DriveSyncBackend,
            default: DriveSyncBackend::S3,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncBackend",
            toml_path: "cloud_sync.drive_sync.backend",
            description: "Where Drive sync stores its encrypted objects: s3, webdav or gist",
        },
        drive_sync_s3_endpoint: DriveSyncS3Endpoint {
            type: String,
            default: String::new(),
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncS3Endpoint",
            toml_path: "cloud_sync.drive_sync.s3_endpoint",
            description: "The S3 or S3-compatible endpoint",
        },
        drive_sync_s3_region: DriveSyncS3Region {
            type: String,
            default: String::new(),
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncS3Region",
            toml_path: "cloud_sync.drive_sync.s3_region",
            description: "The S3 signing region, for example us-east-1 or auto",
        },
        drive_sync_s3_bucket: DriveSyncS3Bucket {
            type: String,
            default: String::new(),
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncS3Bucket",
            toml_path: "cloud_sync.drive_sync.s3_bucket",
            description: "The S3 bucket Drive sync writes to",
        },
        drive_sync_s3_prefix: DriveSyncS3Prefix {
            type: String,
            default: String::new(),
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncS3Prefix",
            toml_path: "cloud_sync.drive_sync.s3_prefix",
            description: "A folder inside the S3 bucket that holds the Drive",
        },
        drive_sync_s3_path_style: DriveSyncS3PathStyle {
            type: bool,
            default: false,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncS3PathStyle",
            toml_path: "cloud_sync.drive_sync.s3_path_style",
            description: "Address the S3 bucket as endpoint/bucket instead of bucket.endpoint",
        },
        drive_sync_s3_access_key_id: DriveSyncS3AccessKeyId {
            type: String,
            default: String::new(),
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncS3AccessKeyId",
            toml_path: "cloud_sync.drive_sync.s3_access_key_id",
            description: "The S3 access key id",
        },
        drive_sync_webdav_url: DriveSyncWebDavUrl {
            type: String,
            default: String::new(),
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncWebDavUrl",
            toml_path: "cloud_sync.drive_sync.webdav_url",
            description: "The WebDAV folder Drive sync writes to",
        },
        drive_sync_webdav_username: DriveSyncWebDavUsername {
            type: String,
            default: String::new(),
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncWebDavUsername",
            toml_path: "cloud_sync.drive_sync.webdav_username",
            description: "The WebDAV user name",
        },
        drive_sync_gist_platform: DriveSyncGistPlatform {
            type: SyncPlatformSetting,
            default: SyncPlatformSetting::GitHub,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
            surface: settings::SettingSurfaces::GUI,
            private: false,
            storage_key: "DriveSyncGistPlatform",
            toml_path: "cloud_sync.drive_sync.gist_platform",
            description: "The gist platform Drive sync uses: github or gitee",
        },
    ]
);

#[cfg(test)]
#[path = "cloud_sync_tests.rs"]
mod tests;
