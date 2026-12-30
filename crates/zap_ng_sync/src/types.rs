// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

//! 云同步通用类型定义
//!
// author: logic
// date: 2026-05-24

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 同步平台
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncPlatform {
    GitHub,
    Gitee,
    /// The storage Drive sync is set up with, encrypted with the sync passphrase.
    DriveStorage,
}

impl SyncPlatform {
    /// 获取平台 API 基础 URL. The Drive storage has none: it is reached through a [`BlobStore`](crate::store::BlobStore).
    pub fn base_url(&self) -> &str {
        match self {
            Self::GitHub => "https://api.github.com",
            Self::Gitee => "https://gitee.com/api/v5",
            Self::DriveStorage => "",
        }
    }

    /// 获取平台显示名称
    pub fn label(&self) -> &str {
        match self {
            Self::GitHub => "GitHub",
            Self::Gitee => "Gitee",
            Self::DriveStorage => "Drive storage",
        }
    }

    /// 获取平台持久化标识
    pub fn to_db_str(&self) -> &str {
        match self {
            Self::GitHub => "github",
            Self::Gitee => "gitee",
            Self::DriveStorage => "drive_storage",
        }
    }
}

/// 同步结果
#[derive(Debug, Clone, PartialEq)]
pub enum SyncResult {
    Success {
        version: i64,
        platform: SyncPlatform,
    },
    Conflict {
        local_version: i64,
        remote_version: i64,
    },
    AlreadyUpToDate {
        version: i64,
    },
}

/// Gist 列表条目（API 返回）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GistEntry {
    pub id: String,
    pub description: Option<String>,
}

/// Gist 详情（API 返回）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GistDetail {
    pub id: String,
    pub files: serde_json::Map<String, serde_json::Value>,
}

/// Gist 中的完整同步数据（顶层结构）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncData {
    pub version: i64,
    pub synced_at: String,
    /// 各 section 的数据，key 为 section 名（如 "ssh"），value 为该 section 的 JSON
    #[serde(flatten)]
    pub sections: serde_json::Map<String, serde_json::Value>,
}

/// 同步引擎错误
#[derive(Debug, Error)]
pub enum SyncEngineError {
    #[error("Encryption error: {0}")]
    Crypto(String),
    #[error("Gist error: {0}")]
    Gist(String),
    /// The Drive storage failed.
    #[error("Storage error: {0}")]
    Store(String),
    /// There is no synced document yet.
    #[error("Nothing has been uploaded yet")]
    NothingStored,
    #[error("Data provider error: {0}")]
    Provider(String),
    #[error("Serialization error: {0}")]
    Serialization(String),
    #[error("Version store error: {0}")]
    VersionStore(String),
}

/// 同步元数据（版本号管理 trait，由调用方实现）
pub trait SyncVersionStore: Send + Sync {
    /// 获取当前同步版本号
    fn get_sync_version(&self) -> Result<i64, SyncEngineError>;
    /// 设置同步版本号
    fn set_sync_version(&self, version: i64) -> Result<(), SyncEngineError>;
    /// 更新同步元数据（时间、平台）
    fn update_sync_meta(&self, time: &str, platform: &str) -> Result<(), SyncEngineError>;
    /// The fingerprint of what was last synced, by which a change made since is told. `None` before the first sync.
    fn get_synced_fingerprint(&self) -> Result<Option<String>, SyncEngineError>;
    fn set_synced_fingerprint(&self, fingerprint: &str) -> Result<(), SyncEngineError>;
}

#[cfg(test)]
#[path = "types_tests.rs"]
mod tests;
