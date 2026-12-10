// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

//! 云同步 Token 安全存储 — 使用 OS 密钥库（Windows Credential Manager / macOS Keychain / Linux Secret Service）。
//!
//! 数据形态: `HashMap<platform_key, token>`, 通过 `serde_json` 序列化后写入
//! `secure_storage` 的 `CloudSyncTokens` 键。
//!
// author: logic
// date: 2026-05-26

use std::collections::HashMap;

use warpui::{Entity, ModelContext, SingletonEntity};
use warpui_extras::secure_storage::{self, AppContextExt};

const SECURE_STORAGE_KEY: &str = "CloudSyncTokens";

/// 平台 Token 在 HashMap 中的 key
pub const GITHUB_TOKEN_KEY: &str = "github_token";
pub const GITEE_TOKEN_KEY: &str = "gitee_token";

/// Drive sync keeps every secret in the keychain too: the S3 secret key, the WebDAV password,
/// the gist token and the passphrase the store is encrypted with.
pub const DRIVE_S3_SECRET_KEY: &str = "drive_s3_secret_key";
pub const DRIVE_WEBDAV_PASSWORD_KEY: &str = "drive_webdav_password";
pub const DRIVE_GIST_TOKEN_KEY: &str = "drive_gist_token";
pub const DRIVE_PASSPHRASE_KEY: &str = "drive_passphrase";

/// 当 Token 发生变化时发出
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudSyncTokenStoreEvent {
    TokensChanged,
}

/// 单例: 管理云同步平台的访问令牌
pub struct CloudSyncTokenStore {
    tokens: HashMap<String, String>,
}

impl CloudSyncTokenStore {
    /// 启动时从 secure storage 读取所有 token
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        Self {
            tokens: Self::load_from_storage(ctx),
        }
    }

    /// 读取指定平台的 token, 若未配置则返回 `None`
    pub fn get(&self, platform_key: &str) -> Option<&str> {
        self.tokens.get(platform_key).map(String::as_str)
    }

    /// 设置/更新某个平台的 token。传入空字符串等价于删除
    pub fn set(&mut self, platform_key: &str, token: String, ctx: &mut ModelContext<Self>) {
        if token.is_empty() {
            self.tokens.remove(platform_key);
        } else {
            self.tokens.insert(platform_key.to_owned(), token);
        }
        ctx.emit(CloudSyncTokenStoreEvent::TokensChanged);
        self.persist(ctx);
    }

    fn load_from_storage(ctx: &mut ModelContext<Self>) -> HashMap<String, String> {
        let raw = match ctx.secure_storage().read_value(SECURE_STORAGE_KEY) {
            Ok(json) => json,
            Err(secure_storage::Error::NotFound) => return HashMap::new(),
            Err(e) => {
                log::error!("Failed to read cloud sync tokens: {e:#}");
                return HashMap::new();
            }
        };
        serde_json::from_str(&raw).unwrap_or_else(|e| {
            log::error!("Failed to deserialize cloud sync tokens: {e:#}");
            HashMap::new()
        })
    }

    fn persist(&self, ctx: &mut ModelContext<Self>) {
        if self.tokens.is_empty() {
            if let Err(e) = ctx.secure_storage().remove_value(SECURE_STORAGE_KEY) {
                log::error!("Failed to remove cloud sync tokens: {e:#}");
            }
            return;
        }
        let json = match serde_json::to_string(&self.tokens) {
            Ok(json) => json,
            Err(e) => {
                log::error!("Failed to serialize cloud sync tokens: {e:#}");
                return;
            }
        };
        if let Err(e) = ctx.secure_storage().write_value(SECURE_STORAGE_KEY, &json) {
            log::error!("Failed to write cloud sync tokens: {e:#}");
        }
    }
}

impl Entity for CloudSyncTokenStore {
    type Event = CloudSyncTokenStoreEvent;
}

impl SingletonEntity for CloudSyncTokenStore {}

#[cfg(test)]
#[path = "cloud_sync_secrets_tests.rs"]
mod tests;
