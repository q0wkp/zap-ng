// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; kept the records of the gist sync alone, with the version store that reads and writes them.

//! The gist sync's own records in the application's database, table `sync_meta`: the version
//! last synced, and when and with which platform.

use diesel::prelude::*;
use diesel::result::Error as DieselError;
use diesel::sqlite::SqliteConnection;
use persistence::model::{NewSyncMeta, SyncMetaRow};
use persistence::schema::sync_meta;
use thiserror::Error;
use zap_ng_sync::{SyncEngineError, SyncVersionStore};

use crate::db::with_conn;

#[derive(Debug, Error)]
pub enum SyncMetaError {
    #[error("database error: {0}")]
    Db(#[from] DieselError),
}

/// 同步元数据仓库，管理 sync_meta 表中的版本号和同步记录
pub struct SyncMetaRepository;

impl SyncMetaRepository {
    /// 获取同步版本号
    pub fn get_sync_version(conn: &mut SqliteConnection) -> Result<i64, SyncMetaError> {
        let row: Option<SyncMetaRow> = sync_meta::table
            .find("sync_version")
            .first(conn)
            .optional()?;
        Ok(row.and_then(|r| r.value.parse().ok()).unwrap_or(0))
    }

    /// 设置同步版本号
    pub fn set_sync_version(
        conn: &mut SqliteConnection,
        version: i64,
    ) -> Result<(), SyncMetaError> {
        let val = version.to_string();
        diesel::replace_into(sync_meta::table)
            .values(NewSyncMeta {
                key: "sync_version",
                value: &val,
            })
            .execute(conn)?;
        Ok(())
    }

    /// The fingerprint of the profiles as they were last synced.
    pub fn get_synced_fingerprint(
        conn: &mut SqliteConnection,
    ) -> Result<Option<String>, SyncMetaError> {
        let row: Option<SyncMetaRow> = sync_meta::table
            .find("synced_fingerprint")
            .first(conn)
            .optional()?;
        Ok(row.map(|r| r.value))
    }

    pub fn set_synced_fingerprint(
        conn: &mut SqliteConnection,
        fingerprint: &str,
    ) -> Result<(), SyncMetaError> {
        diesel::replace_into(sync_meta::table)
            .values(NewSyncMeta {
                key: "synced_fingerprint",
                value: fingerprint,
            })
            .execute(conn)?;
        Ok(())
    }

    /// 获取上次同步时间
    pub fn get_last_sync_time(conn: &mut SqliteConnection) -> Result<String, SyncMetaError> {
        let row: Option<SyncMetaRow> = sync_meta::table
            .find("last_sync_time")
            .first(conn)
            .optional()?;
        Ok(row.map(|r| r.value).unwrap_or_default())
    }

    /// 获取上次同步平台
    pub fn get_last_sync_platform(conn: &mut SqliteConnection) -> Result<String, SyncMetaError> {
        let row: Option<SyncMetaRow> = sync_meta::table
            .find("last_sync_platform")
            .first(conn)
            .optional()?;
        Ok(row.map(|r| r.value).unwrap_or_default())
    }

    /// 更新同步元数据
    pub fn update_sync_meta(
        conn: &mut SqliteConnection,
        last_time: &str,
        last_platform: &str,
    ) -> Result<(), SyncMetaError> {
        diesel::replace_into(sync_meta::table)
            .values(&[
                NewSyncMeta {
                    key: "last_sync_time",
                    value: last_time,
                },
                NewSyncMeta {
                    key: "last_sync_platform",
                    value: last_platform,
                },
            ])
            .execute(conn)?;
        Ok(())
    }
}

/// 数据库同步版本存储适配器
pub struct DbVersionStore;

impl SyncVersionStore for DbVersionStore {
    fn get_sync_version(&self) -> Result<i64, SyncEngineError> {
        with_conn(|c| Ok(SyncMetaRepository::get_sync_version(c)?))
            .map_err(|e| SyncEngineError::VersionStore(e.to_string()))
    }

    fn set_sync_version(&self, version: i64) -> Result<(), SyncEngineError> {
        with_conn(|c| Ok(SyncMetaRepository::set_sync_version(c, version)?))
            .map_err(|e| SyncEngineError::VersionStore(e.to_string()))
    }

    fn update_sync_meta(&self, time: &str, platform: &str) -> Result<(), SyncEngineError> {
        with_conn(|c| Ok(SyncMetaRepository::update_sync_meta(c, time, platform)?))
            .map_err(|e| SyncEngineError::VersionStore(e.to_string()))
    }

    fn get_synced_fingerprint(&self) -> Result<Option<String>, SyncEngineError> {
        with_conn(|c| Ok(SyncMetaRepository::get_synced_fingerprint(c)?))
            .map_err(|e| SyncEngineError::VersionStore(e.to_string()))
    }

    fn set_synced_fingerprint(&self, fingerprint: &str) -> Result<(), SyncEngineError> {
        with_conn(|c| Ok(SyncMetaRepository::set_synced_fingerprint(c, fingerprint)?))
            .map_err(|e| SyncEngineError::VersionStore(e.to_string()))
    }
}

/// An in-memory database holding the `sync_meta` table, as its migration creates it.
#[cfg(test)]
pub(crate) fn setup_in_memory() -> SqliteConnection {
    use diesel::connection::SimpleConnection;
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    conn.batch_execute(include_str!(
        "../../persistence/migrations/2026-05-24-150000_add_sync_meta/up.sql"
    ))
    .unwrap();
    conn
}

#[cfg(test)]
#[path = "sync_meta_tests.rs"]
mod tests;
