// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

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
}

impl SyncPlatformSetting {
    /// 转换为 zap_ng_sync::SyncPlatform
    pub fn to_sync_platform(self) -> zap_ng_sync::SyncPlatform {
        match self {
            Self::GitHub => zap_ng_sync::SyncPlatform::GitHub,
            Self::Gitee => zap_ng_sync::SyncPlatform::Gitee,
        }
    }

    /// 获取显示名称
    pub fn label(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::Gitee => "Gitee",
        }
    }
}

impl std::fmt::Display for SyncPlatformSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label())
    }
}

define_settings_group!(CloudSyncSettings,
    settings: [
        sync_platform: SyncPlatform {
            type: SyncPlatformSetting,
            default: SyncPlatformSetting::GitHub,
            supported_platforms: SupportedPlatforms::ALL,
            sync_to_cloud: SyncToCloud::Never,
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
            private: false,
            storage_key: "CloudSyncAutoSync",
            toml_path: "cloud_sync.auto_sync",
            description: "Auto sync on config change",
        },
    ]
);

#[cfg(test)]
#[path = "cloud_sync_tests.rs"]
mod tests;
