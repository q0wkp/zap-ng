// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

//! 同步引擎
//!
// author: logic
// date: 2026-05-24

use chrono::Utc;

use crate::gist_client::{GistClientError, GistOps};
use crate::types::*;

/// 数据提供者 trait，各业务模块实现此 trait 接入同步
pub trait SyncDataProvider: Send + Sync {
    /// 数据所属的 section key（如 "ssh"）
    fn section_key(&self) -> &str;

    /// 收集本地数据，返回该 section 的 JSON Value
    fn collect_data(&self, token: &str) -> Result<serde_json::Value, SyncEngineError>;

    /// A fingerprint of the local data, the same for as long as neither the data nor `token` changes (what
    /// [`Self::collect_data`] returns differs every time, since encryption does). `None` when there is no data here.
    fn fingerprint(&self, token: &str) -> Result<Option<String>, SyncEngineError>;

    /// 将云端数据应用到本地
    fn apply_data(&self, token: &str, data: &serde_json::Value) -> Result<(), SyncEngineError>;
}

/// Where this device stands.
struct Local {
    /// The version it last synced.
    version: i64,
    /// The fingerprint of its data now, empty when it has none.
    fingerprint: String,
    /// Whether its data changed since it last synced.
    changed: bool,
}

impl Local {
    fn read(
        token: &str,
        providers: &[&dyn SyncDataProvider],
        version_store: &dyn SyncVersionStore,
    ) -> Result<Self, SyncEngineError> {
        tokio::task::block_in_place(|| {
            let fingerprint = fingerprint(token, providers)?;
            let synced = version_store.get_synced_fingerprint()?.unwrap_or_default();
            Ok(Self {
                version: version_store.get_sync_version()?,
                changed: fingerprint != synced,
                fingerprint,
            })
        })
    }
}

fn fingerprint(
    token: &str,
    providers: &[&dyn SyncDataProvider],
) -> Result<String, SyncEngineError> {
    let mut parts = Vec::new();
    for provider in providers {
        if let Some(fingerprint) = provider.fingerprint(token)? {
            parts.push(format!("{}={fingerprint}", provider.section_key()));
        }
    }
    Ok(parts.join(" "))
}

/// Notes that this device now has what is stored as `version`.
fn note_synced(
    version_store: &dyn SyncVersionStore,
    version: i64,
    fingerprint: &str,
    platform: SyncPlatform,
) -> Result<(), SyncEngineError> {
    tokio::task::block_in_place(|| {
        version_store.set_sync_version(version)?;
        version_store.set_synced_fingerprint(fingerprint)?;
        version_store.update_sync_meta(&Utc::now().to_rfc3339(), platform.to_db_str())
    })
}

fn client_error(error: GistClientError) -> SyncEngineError {
    match error {
        GistClientError::Store(detail) => SyncEngineError::Store(detail),
        error => SyncEngineError::Gist(error.to_string()),
    }
}

/// 同步引擎，负责上传/下载同步数据到 Gist
pub struct SyncEngine<C: GistOps> {
    client: C,
}

impl<C: GistOps> SyncEngine<C> {
    /// 使用自定义 GistOps 实现创建引擎
    pub fn with_client(client: C) -> Self {
        Self { client }
    }

    /// 上传数据到指定平台. A change made here since the last sync makes a new version.
    pub async fn upload(
        &self,
        platform: SyncPlatform,
        token: &str,
        providers: &[&dyn SyncDataProvider],
        version_store: &dyn SyncVersionStore,
    ) -> Result<SyncResult, SyncEngineError> {
        let local = Local::read(token, providers, version_store)?;
        let new_version = local.version + i64::from(local.changed);

        let mut sections = serde_json::Map::new();
        for provider in providers {
            let data = tokio::task::block_in_place(|| provider.collect_data(token))?;
            sections.insert(provider.section_key().to_string(), data);
        }

        let sync_data = SyncData {
            version: new_version,
            synced_at: Utc::now().to_rfc3339(),
            sections,
        };

        let content = serde_json::to_string_pretty(&sync_data)
            .map_err(|e| SyncEngineError::Serialization(e.to_string()))?;

        let token_owned = token.to_string();

        if let Some(gist_id) = self
            .client
            .find_gist(platform, token_owned.clone())
            .await
            .map_err(client_error)?
        {
            let remote_content = self
                .client
                .get_gist_content(platform, token_owned.clone(), gist_id.clone())
                .await
                .map_err(client_error)?;
            let remote_data: SyncData = serde_json::from_str(&remote_content)
                .map_err(|e| SyncEngineError::Serialization(e.to_string()))?;

            // 严格 > 才算冲突;== 表示本地与远程同处一个版本,没有本地改动时无需重复上传
            if remote_data.version > local.version {
                return Ok(SyncResult::Conflict {
                    local_version: local.version,
                    remote_version: remote_data.version,
                });
            }
            if remote_data.version == local.version && !local.changed {
                return Ok(SyncResult::AlreadyUpToDate {
                    version: local.version,
                });
            }

            self.client
                .update_gist(platform, token_owned, gist_id, content)
                .await
                .map_err(client_error)?;
        } else {
            self.client
                .create_gist(platform, token_owned, content)
                .await
                .map_err(client_error)?;
        }

        note_synced(version_store, new_version, &local.fingerprint, platform)?;
        Ok(SyncResult::Success {
            version: new_version,
            platform,
        })
    }

    /// 从指定平台下载数据. What is here is replaced, also where it changed since the last sync.
    pub async fn download(
        &self,
        platform: SyncPlatform,
        token: &str,
        providers: &[&dyn SyncDataProvider],
        version_store: &dyn SyncVersionStore,
    ) -> Result<SyncResult, SyncEngineError> {
        self.download_as(platform, token, providers, version_store, true)
            .await
    }

    /// The download nobody asked for, of the automatic sync: a change made here since the last sync is not
    /// replaced but told as a conflict.
    pub async fn download_unless_changed(
        &self,
        platform: SyncPlatform,
        token: &str,
        providers: &[&dyn SyncDataProvider],
        version_store: &dyn SyncVersionStore,
    ) -> Result<SyncResult, SyncEngineError> {
        self.download_as(platform, token, providers, version_store, false)
            .await
    }

    async fn download_as(
        &self,
        platform: SyncPlatform,
        token: &str,
        providers: &[&dyn SyncDataProvider],
        version_store: &dyn SyncVersionStore,
        replaces_changes: bool,
    ) -> Result<SyncResult, SyncEngineError> {
        let token_owned = token.to_string();

        let gist_id = self
            .client
            .find_gist(platform, token_owned.clone())
            .await
            .map_err(client_error)?
            .ok_or(SyncEngineError::NothingStored)?;

        let remote_content = self
            .client
            .get_gist_content(platform, token_owned, gist_id)
            .await
            .map_err(client_error)?;
        let remote_data: SyncData = serde_json::from_str(&remote_content)
            .map_err(|e| SyncEngineError::Serialization(e.to_string()))?;

        let local_version = tokio::task::block_in_place(|| version_store.get_sync_version())?;

        if remote_data.version <= local_version {
            return Ok(SyncResult::AlreadyUpToDate {
                version: remote_data.version,
            });
        }

        if !replaces_changes && Local::read(token, providers, version_store)?.changed {
            return Ok(SyncResult::Conflict {
                local_version,
                remote_version: remote_data.version,
            });
        }

        for provider in providers {
            let key = provider.section_key();
            if let Some(section_data) = remote_data.sections.get(key) {
                tokio::task::block_in_place(|| provider.apply_data(token, section_data))?;
            }
        }

        let fingerprint = tokio::task::block_in_place(|| fingerprint(token, providers))?;
        note_synced(version_store, remote_data.version, &fingerprint, platform)?;

        Ok(SyncResult::Success {
            version: remote_data.version,
            platform,
        })
    }

    /// 强制上传，忽略远程版本冲突。版本号由引擎内部管理，失败时回滚
    pub async fn force_upload(
        &self,
        platform: SyncPlatform,
        token: &str,
        providers: &[&dyn SyncDataProvider],
        version_store: &dyn SyncVersionStore,
    ) -> Result<SyncResult, SyncEngineError> {
        let local = Local::read(token, providers, version_store)?;
        let local_version = local.version;

        let mut sections = serde_json::Map::new();
        for provider in providers {
            let data = tokio::task::block_in_place(|| provider.collect_data(token))?;
            sections.insert(provider.section_key().to_string(), data);
        }

        let token_owned = token.to_string();

        // 查找已有 Gist
        let gist_id = self
            .client
            .find_gist(platform, token_owned.clone())
            .await
            .map_err(client_error)?;

        // 确定远程版本号
        let remote_version = if let Some(ref gid) = gist_id {
            let remote_content = self
                .client
                .get_gist_content(platform, token_owned.clone(), gid.clone())
                .await
                .map_err(client_error)?;
            let remote_data: SyncData = serde_json::from_str(&remote_content)
                .map_err(|e| SyncEngineError::Serialization(e.to_string()))?;
            Some(remote_data.version)
        } else {
            None
        };

        let new_version = std::cmp::max(local_version, remote_version.unwrap_or(0)) + 1;

        let sync_data = SyncData {
            version: new_version,
            synced_at: Utc::now().to_rfc3339(),
            sections,
        };
        let content = serde_json::to_string_pretty(&sync_data)
            .map_err(|e| SyncEngineError::Serialization(e.to_string()))?;

        // 先递增版本号
        tokio::task::block_in_place(|| version_store.set_sync_version(new_version))?;

        // 上传，失败时回滚版本号
        let upload_result = if let Some(gid) = gist_id {
            self.client
                .update_gist(platform, token_owned, gid, content)
                .await
        } else {
            self.client
                .create_gist(platform, token_owned, content)
                .await
                .map(|_| ())
        };

        if let Err(e) = upload_result {
            // 把上传错误与回滚错误聚合后返回,而不是吞掉回滚错误。
            // 回滚失败时本地 sync_version 卡在 new_version,后续上传会
            // 用本地状态意外覆盖远程,必须让调用方看到。
            let rollback_msg = match tokio::task::block_in_place(|| {
                version_store.set_sync_version(local_version)
            }) {
                Ok(()) => String::new(),
                Err(rollback_err) => {
                    log::error!("强制上传失败后回滚版本号失败: {rollback_err}");
                    format!(
                        " (回滚 sync_version 也失败: {rollback_err},本地版本卡在 {new_version},请手动改回 {local_version})"
                    )
                }
            };
            let message = format!("{e}{rollback_msg}");
            return Err(match e {
                GistClientError::Store(_) => SyncEngineError::Store(message),
                _ => SyncEngineError::Gist(message),
            });
        }

        note_synced(version_store, new_version, &local.fingerprint, platform)?;

        Ok(SyncResult::Success {
            version: new_version,
            platform,
        })
    }

    /// 获取本地版本号
    pub fn get_local_version(version_store: &dyn SyncVersionStore) -> Result<i64, SyncEngineError> {
        version_store.get_sync_version()
    }
}

#[cfg(test)]
#[path = "sync_engine_tests.rs"]
mod tests;
