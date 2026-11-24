// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: stored a saved SSH server's zmx session in the repository; renamed the Warp and Zap names to ZapNG.

//! Diesel CRUD over `ssh_nodes` + `ssh_servers`。返回的全部是 `crate::types`
//! 里的 plain 数据结构,把 ORM 细节挡在 crate 边界内。
//!
//! 所有写操作都把 sort_order 默认放在同 parent 下当前最大 +1,UI 不关心顺序时
//! 直接 append。move_node 调用方负责传新的 sort_order。

use chrono::Utc;
use diesel::prelude::*;
use diesel::result::Error as DieselError;
use diesel::sqlite::SqliteConnection;
use persistence::model::{
    NewSshNode, NewSshOneKeyCredential, NewSshServer, NewSyncMeta, SshNodeRow,
    SshOneKeyCredentialRow, SshServerRow, SyncMetaRow,
};
use persistence::schema::{ssh_nodes, ssh_onekey_credentials, ssh_servers, sync_meta};
use thiserror::Error;
use uuid::Uuid;

use crate::secrets::SecretKind;
use crate::types::{
    AuthType, NodeKind, OneKeyCredentialKind, ResolvedSshAuth, SshNode, SshOneKeyCredential,
    SshServerInfo,
};

#[derive(Debug, Error)]
pub enum SshRepositoryError {
    #[error("database error: {0}")]
    Db(#[from] DieselError),
    #[error("node not found: {0}")]
    NotFound(String),
    #[error("invalid value in db column `{column}`: {value}")]
    InvalidEnum { column: &'static str, value: String },
}

/// 数据访问层。每个方法都接受 `&mut SqliteConnection`,调用方持有连接,
/// 这样事务边界由调用方决定(典型 UI 模型层每次操作开一个新事务)。
pub struct SshRepository;

impl SshRepository {
    /// 列所有节点(folder + server),不含详情。调用方排成树。
    pub fn list_nodes(conn: &mut SqliteConnection) -> Result<Vec<SshNode>, SshRepositoryError> {
        let rows: Vec<SshNodeRow> = ssh_nodes::table
            .order((ssh_nodes::parent_id.asc(), ssh_nodes::sort_order.asc()))
            .load(conn)?;
        rows.into_iter().map(node_from_row).collect()
    }

    pub fn get_server(
        conn: &mut SqliteConnection,
        node_id: &str,
    ) -> Result<Option<SshServerInfo>, SshRepositoryError> {
        let row: Option<SshServerRow> = ssh_servers::table.find(node_id).first(conn).optional()?;
        row.map(server_from_row).transpose()
    }

    pub fn create_folder(
        conn: &mut SqliteConnection,
        parent_id: Option<&str>,
        name: &str,
    ) -> Result<SshNode, SshRepositoryError> {
        let id = new_uuid();
        let sort = next_sort_order(conn, parent_id)?;
        diesel::insert_into(ssh_nodes::table)
            .values(NewSshNode {
                id: &id,
                parent_id,
                kind: NodeKind::Folder.as_db_str(),
                name,
                sort_order: sort,
            })
            .execute(conn)?;
        let _ = Self::increment_sync_version(conn);
        Self::get_node(conn, &id)
    }

    pub fn create_server(
        conn: &mut SqliteConnection,
        parent_id: Option<&str>,
        name: &str,
        info: &SshServerInfo,
    ) -> Result<SshNode, SshRepositoryError> {
        let id = new_uuid();
        let sort = next_sort_order(conn, parent_id)?;
        conn.transaction::<_, DieselError, _>(|conn| {
            diesel::insert_into(ssh_nodes::table)
                .values(NewSshNode {
                    id: &id,
                    parent_id,
                    kind: NodeKind::Server.as_db_str(),
                    name,
                    sort_order: sort,
                })
                .execute(conn)?;
            diesel::insert_into(ssh_servers::table)
                .values(NewSshServer {
                    node_id: &id,
                    host: &info.host,
                    port: info.port as i32,
                    username: &info.username,
                    auth_type: info.auth_type.as_db_str(),
                    key_path: info.key_path.as_deref(),
                    startup_command: info.startup_command.as_deref(),
                    notes: info.notes.as_deref(),
                    credential_id: info.credential_id.as_deref(),
                    zmx_session: info.zmx_session.as_deref(),
                })
                .execute(conn)?;
            Ok(())
        })?;
        let _ = Self::increment_sync_version(conn);
        Self::get_node(conn, &id)
    }

    pub fn rename_node(
        conn: &mut SqliteConnection,
        node_id: &str,
        new_name: &str,
    ) -> Result<(), SshRepositoryError> {
        let n = diesel::update(ssh_nodes::table.find(node_id))
            .set((
                ssh_nodes::name.eq(new_name),
                ssh_nodes::updated_at.eq(Utc::now().naive_utc()),
            ))
            .execute(conn)?;
        if n == 0 {
            return Err(SshRepositoryError::NotFound(node_id.to_string()));
        }
        let _ = Self::increment_sync_version(conn);
        Ok(())
    }

    pub fn update_server(
        conn: &mut SqliteConnection,
        info: &SshServerInfo,
    ) -> Result<(), SshRepositoryError> {
        let n = diesel::update(ssh_servers::table.find(&info.node_id))
            .set((
                ssh_servers::host.eq(&info.host),
                ssh_servers::port.eq(info.port as i32),
                ssh_servers::username.eq(&info.username),
                ssh_servers::auth_type.eq(info.auth_type.as_db_str()),
                ssh_servers::key_path.eq(info.key_path.as_deref()),
                ssh_servers::startup_command.eq(info.startup_command.as_deref()),
                ssh_servers::zmx_session.eq(info.zmx_session.as_deref()),
                ssh_servers::notes.eq(info.notes.as_deref()),
                ssh_servers::credential_id.eq(info.credential_id.as_deref()),
            ))
            .execute(conn)?;
        if n == 0 {
            return Err(SshRepositoryError::NotFound(info.node_id.clone()));
        }
        diesel::update(ssh_nodes::table.find(&info.node_id))
            .set(ssh_nodes::updated_at.eq(Utc::now().naive_utc()))
            .execute(conn)?;
        let _ = Self::increment_sync_version(conn);
        Ok(())
    }

    /// 删除节点,ON DELETE CASCADE 会同步删 children + ssh_servers 行。
    /// 调用方负责清 keychain 里对应的 secret。
    pub fn delete_node(
        conn: &mut SqliteConnection,
        node_id: &str,
    ) -> Result<(), SshRepositoryError> {
        let n = diesel::delete(ssh_nodes::table.find(node_id)).execute(conn)?;
        if n == 0 {
            return Err(SshRepositoryError::NotFound(node_id.to_string()));
        }
        let _ = Self::increment_sync_version(conn);
        Ok(())
    }

    /// 同时支持改 parent + 改顺序。new_parent_id=None 表示移到 root。
    pub fn move_node(
        conn: &mut SqliteConnection,
        node_id: &str,
        new_parent_id: Option<&str>,
        new_sort_order: i32,
    ) -> Result<(), SshRepositoryError> {
        let n = diesel::update(ssh_nodes::table.find(node_id))
            .set((
                ssh_nodes::parent_id.eq(new_parent_id),
                ssh_nodes::sort_order.eq(new_sort_order),
                ssh_nodes::updated_at.eq(Utc::now().naive_utc()),
            ))
            .execute(conn)?;
        if n == 0 {
            return Err(SshRepositoryError::NotFound(node_id.to_string()));
        }
        let _ = Self::increment_sync_version(conn);
        Ok(())
    }

    /// 将节点移动到目标 parent 的末尾(new_parent_id=None 表示移到 root)。
    /// 自动计算 sort_order 为目标 parent 下当前最大值 +1，排除自身避免同父节点移动时跳号。
    pub fn move_node_to_end(
        conn: &mut SqliteConnection,
        node_id: &str,
        new_parent_id: Option<&str>,
    ) -> Result<(), SshRepositoryError> {
        let sort = next_sort_order_excluding(conn, new_parent_id, node_id)?;
        Self::move_node(conn, node_id, new_parent_id, sort)
    }

    pub fn touch_last_connected(
        conn: &mut SqliteConnection,
        node_id: &str,
    ) -> Result<(), SshRepositoryError> {
        diesel::update(ssh_servers::table.find(node_id))
            .set(ssh_servers::last_connected_at.eq(Some(Utc::now().naive_utc())))
            .execute(conn)?;
        Ok(())
    }

    pub fn list_onekey_credentials(
        conn: &mut SqliteConnection,
    ) -> Result<Vec<SshOneKeyCredential>, SshRepositoryError> {
        let rows: Vec<SshOneKeyCredentialRow> = ssh_onekey_credentials::table
            .order(ssh_onekey_credentials::label.asc())
            .load(conn)?;
        rows.into_iter().map(onekey_from_row).collect()
    }

    pub fn get_onekey_credential(
        conn: &mut SqliteConnection,
        credential_id: &str,
    ) -> Result<Option<SshOneKeyCredential>, SshRepositoryError> {
        let row: Option<SshOneKeyCredentialRow> = ssh_onekey_credentials::table
            .find(credential_id)
            .first(conn)
            .optional()?;
        row.map(onekey_from_row).transpose()
    }

    pub fn create_onekey_credential(
        conn: &mut SqliteConnection,
        label: &str,
        username: &str,
        kind: OneKeyCredentialKind,
        key_path: Option<&str>,
    ) -> Result<SshOneKeyCredential, SshRepositoryError> {
        let id = new_uuid();
        diesel::insert_into(ssh_onekey_credentials::table)
            .values(NewSshOneKeyCredential {
                id: &id,
                label,
                username,
                kind: kind.as_db_str(),
                key_path,
            })
            .execute(conn)?;
        let _ = Self::increment_sync_version(conn);
        Self::get_onekey_credential(conn, &id)?.ok_or_else(|| SshRepositoryError::NotFound(id))
    }

    pub fn update_onekey_credential(
        conn: &mut SqliteConnection,
        credential: &SshOneKeyCredential,
    ) -> Result<(), SshRepositoryError> {
        let n = diesel::update(ssh_onekey_credentials::table.find(&credential.id))
            .set((
                ssh_onekey_credentials::label.eq(&credential.label),
                ssh_onekey_credentials::username.eq(&credential.username),
                ssh_onekey_credentials::kind.eq(credential.kind.as_db_str()),
                ssh_onekey_credentials::key_path.eq(credential.key_path.as_deref()),
                ssh_onekey_credentials::updated_at.eq(Utc::now().naive_utc()),
            ))
            .execute(conn)?;
        if n == 0 {
            return Err(SshRepositoryError::NotFound(credential.id.clone()));
        }
        let _ = Self::increment_sync_version(conn);
        Ok(())
    }

    pub fn delete_onekey_credential(
        conn: &mut SqliteConnection,
        credential_id: &str,
    ) -> Result<(), SshRepositoryError> {
        let n = diesel::delete(ssh_onekey_credentials::table.find(credential_id)).execute(conn)?;
        if n == 0 {
            return Err(SshRepositoryError::NotFound(credential_id.to_string()));
        }
        let _ = Self::increment_sync_version(conn);
        Ok(())
    }

    pub fn resolve_server_auth(
        conn: &mut SqliteConnection,
        server: &SshServerInfo,
    ) -> Result<ResolvedSshAuth, SshRepositoryError> {
        match server.auth_type {
            AuthType::Password => Ok(ResolvedSshAuth {
                username: server.username.clone(),
                auth_type: AuthType::Password,
                key_path: None,
                secret_lookup_id: server.node_id.clone(),
                secret_kind: SecretKind::Password,
            }),
            AuthType::Key => Ok(ResolvedSshAuth {
                username: server.username.clone(),
                auth_type: AuthType::Key,
                key_path: server.key_path.clone(),
                secret_lookup_id: server.node_id.clone(),
                secret_kind: SecretKind::Passphrase,
            }),
            AuthType::OneKey => {
                let Some(credential_id) = server.credential_id.as_deref() else {
                    return Err(SshRepositoryError::NotFound(
                        "onekey credential".to_string(),
                    ));
                };
                let Some(credential) = Self::get_onekey_credential(conn, credential_id)? else {
                    return Err(SshRepositoryError::NotFound(credential_id.to_string()));
                };
                Ok(ResolvedSshAuth {
                    username: credential.username,
                    auth_type: match credential.kind {
                        OneKeyCredentialKind::Password => AuthType::Password,
                        OneKeyCredentialKind::Key => AuthType::Key,
                    },
                    key_path: credential.key_path,
                    secret_lookup_id: credential_id.to_string(),
                    secret_kind: match credential.kind {
                        OneKeyCredentialKind::Password => SecretKind::OneKeyPassword,
                        OneKeyCredentialKind::Key => SecretKind::Passphrase,
                    },
                })
            }
        }
    }

    /// 更新单个 folder 的折叠状态。Server 节点也允许设(虽然 UI 不用),
    /// 简化调用方逻辑。
    pub fn set_collapsed(
        conn: &mut SqliteConnection,
        node_id: &str,
        collapsed: bool,
    ) -> Result<(), SshRepositoryError> {
        let n = diesel::update(ssh_nodes::table.find(node_id))
            .set((
                ssh_nodes::is_collapsed.eq(collapsed),
                ssh_nodes::updated_at.eq(Utc::now().naive_utc()),
            ))
            .execute(conn)?;
        if n == 0 {
            return Err(SshRepositoryError::NotFound(node_id.to_string()));
        }
        Ok(())
    }

    /// 递增同步版本号
    pub fn increment_sync_version(conn: &mut SqliteConnection) -> Result<i64, SshRepositoryError> {
        SyncMetaRepository::increment_sync_version(conn)
    }

    /// 把所有 folder 节点的 `is_collapsed` 一次性设成给定值。
    pub fn set_all_folders_collapsed(
        conn: &mut SqliteConnection,
        collapsed: bool,
    ) -> Result<(), SshRepositoryError> {
        diesel::update(ssh_nodes::table.filter(ssh_nodes::kind.eq(NodeKind::Folder.as_db_str())))
            .set((
                ssh_nodes::is_collapsed.eq(collapsed),
                ssh_nodes::updated_at.eq(Utc::now().naive_utc()),
            ))
            .execute(conn)?;
        Ok(())
    }

    fn get_node(conn: &mut SqliteConnection, node_id: &str) -> Result<SshNode, SshRepositoryError> {
        let row: SshNodeRow = ssh_nodes::table
            .find(node_id)
            .first(conn)
            .map_err(|e| match e {
                DieselError::NotFound => SshRepositoryError::NotFound(node_id.to_string()),
                other => SshRepositoryError::Db(other),
            })?;
        node_from_row(row)
    }
}

fn next_sort_order(
    conn: &mut SqliteConnection,
    parent_id: Option<&str>,
) -> Result<i32, SshRepositoryError> {
    let max: Option<i32> = match parent_id {
        Some(p) => ssh_nodes::table
            .filter(ssh_nodes::parent_id.eq(p))
            .select(diesel::dsl::max(ssh_nodes::sort_order))
            .first(conn)?,
        None => ssh_nodes::table
            .filter(ssh_nodes::parent_id.is_null())
            .select(diesel::dsl::max(ssh_nodes::sort_order))
            .first(conn)?,
    };
    Ok(max.unwrap_or(-1) + 1)
}

/// 计算目标 parent 下的下一个 sort_order，排除指定节点（避免同父节点移动时跳号）。
fn next_sort_order_excluding(
    conn: &mut SqliteConnection,
    parent_id: Option<&str>,
    exclude_node_id: &str,
) -> Result<i32, SshRepositoryError> {
    let max: Option<i32> = match parent_id {
        Some(p) => ssh_nodes::table
            .filter(ssh_nodes::parent_id.eq(p))
            .filter(ssh_nodes::id.ne(exclude_node_id))
            .select(diesel::dsl::max(ssh_nodes::sort_order))
            .first(conn)?,
        None => ssh_nodes::table
            .filter(ssh_nodes::parent_id.is_null())
            .filter(ssh_nodes::id.ne(exclude_node_id))
            .select(diesel::dsl::max(ssh_nodes::sort_order))
            .first(conn)?,
    };
    Ok(max.unwrap_or(-1) + 1)
}

fn new_uuid() -> String {
    Uuid::new_v4().to_string()
}

fn node_from_row(r: SshNodeRow) -> Result<SshNode, SshRepositoryError> {
    let kind = NodeKind::parse(&r.kind).ok_or_else(|| SshRepositoryError::InvalidEnum {
        column: "ssh_nodes.kind",
        value: r.kind.clone(),
    })?;
    Ok(SshNode {
        id: r.id,
        parent_id: r.parent_id,
        kind,
        name: r.name,
        sort_order: r.sort_order,
        created_at: r.created_at,
        updated_at: r.updated_at,
        is_collapsed: r.is_collapsed,
    })
}

fn server_from_row(r: SshServerRow) -> Result<SshServerInfo, SshRepositoryError> {
    let auth = AuthType::parse(&r.auth_type).ok_or_else(|| SshRepositoryError::InvalidEnum {
        column: "ssh_servers.auth_type",
        value: r.auth_type.clone(),
    })?;
    Ok(SshServerInfo {
        node_id: r.node_id,
        host: r.host,
        port: r.port as u16,
        username: r.username,
        auth_type: auth,
        key_path: r.key_path,
        startup_command: r.startup_command,
        zmx_session: r.zmx_session,
        notes: r.notes,
        last_connected_at: r.last_connected_at,
        credential_id: r.credential_id,
    })
}

fn onekey_from_row(r: SshOneKeyCredentialRow) -> Result<SshOneKeyCredential, SshRepositoryError> {
    let kind =
        OneKeyCredentialKind::parse(&r.kind).ok_or_else(|| SshRepositoryError::InvalidEnum {
            column: "ssh_onekey_credentials.kind",
            value: r.kind.clone(),
        })?;
    Ok(SshOneKeyCredential {
        id: r.id,
        label: r.label,
        username: r.username,
        kind,
        key_path: r.key_path,
        created_at: r.created_at,
        updated_at: r.updated_at,
    })
}

/// 同步元数据仓库，管理 sync_meta 表中的版本号和同步记录
pub struct SyncMetaRepository;

impl SyncMetaRepository {
    /// 获取同步版本号
    pub fn get_sync_version(conn: &mut SqliteConnection) -> Result<i64, SshRepositoryError> {
        let row: Option<SyncMetaRow> = sync_meta::table
            .find("sync_version")
            .first(conn)
            .optional()?;
        Ok(row.and_then(|r| r.value.parse().ok()).unwrap_or(0))
    }

    /// 递增同步版本号并返回新值
    pub fn increment_sync_version(conn: &mut SqliteConnection) -> Result<i64, SshRepositoryError> {
        let current = Self::get_sync_version(conn)?;
        let new_version = current + 1;
        let val = new_version.to_string();
        diesel::replace_into(sync_meta::table)
            .values(NewSyncMeta {
                key: "sync_version",
                value: &val,
            })
            .execute(conn)?;
        Ok(new_version)
    }

    /// 设置同步版本号
    pub fn set_sync_version(
        conn: &mut SqliteConnection,
        version: i64,
    ) -> Result<(), SshRepositoryError> {
        let val = version.to_string();
        diesel::replace_into(sync_meta::table)
            .values(NewSyncMeta {
                key: "sync_version",
                value: &val,
            })
            .execute(conn)?;
        Ok(())
    }

    /// 获取上次同步时间
    pub fn get_last_sync_time(conn: &mut SqliteConnection) -> Result<String, SshRepositoryError> {
        let row: Option<SyncMetaRow> = sync_meta::table
            .find("last_sync_time")
            .first(conn)
            .optional()?;
        Ok(row.map(|r| r.value).unwrap_or_default())
    }

    /// 获取上次同步平台
    pub fn get_last_sync_platform(
        conn: &mut SqliteConnection,
    ) -> Result<String, SshRepositoryError> {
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
    ) -> Result<(), SshRepositoryError> {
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

/// 测试用:把 SSH 相关 migrations 全部跑一遍在内存 SQLite。新增 migration
/// 时这里要追加 include_str!。
#[cfg(test)]
pub(crate) fn setup_in_memory() -> SqliteConnection {
    use diesel::connection::SimpleConnection;
    let mut conn = SqliteConnection::establish(":memory:").unwrap();
    conn.batch_execute("PRAGMA foreign_keys = ON;").unwrap();
    for up in [
        include_str!(
            "../../persistence/migrations/2026-05-04-120000_add_ssh_manager_tables/up.sql"
        ),
        include_str!(
            "../../persistence/migrations/2026-05-04-130000_add_ssh_nodes_is_collapsed/up.sql"
        ),
        include_str!(
            "../../persistence/migrations/2026-05-23-140000_add_startup_command_and_notes/up.sql"
        ),
        include_str!("../../persistence/migrations/2026-05-24-150000_add_sync_meta/up.sql"),
        include_str!(
            "../../persistence/migrations/2026-06-08-120000_add_ssh_onekey_credentials/up.sql"
        ),
        include_str!(
            "../../persistence/migrations/2026-06-09-160000_add_ssh_onekey_key_type/up.sql"
        ),
        include_str!("../../persistence/migrations/2026-11-01-000000_add_ssh_zmx_session/up.sql"),
    ] {
        conn.batch_execute(up).unwrap();
    }
    conn
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
