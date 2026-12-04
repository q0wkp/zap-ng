// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Turning the hosts of the earlier SSH manager, a tree of folders and servers in the
//! database, into profiles and groups.

use std::collections::HashSet;

use super::document::{CredentialKind, Profile, ProfileGroup, ProfilesDocument, SharedCredential};
use super::settings::{AuthMethod, LoginScript, ProfileSettings};
use crate::types::{
    AuthType, NodeKind, OneKeyCredentialKind, SshNode, SshOneKeyCredential, SshServerInfo,
};

/// What the earlier SSH manager stored.
#[derive(Clone, Debug, Default)]
pub struct LegacyHosts {
    pub nodes: Vec<SshNode>,
    pub servers: Vec<SshServerInfo>,
    pub credentials: Vec<SshOneKeyCredential>,
}

impl LegacyHosts {
    /// The ids of everything in it.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.nodes.iter().map(|node| node.id.as_str()).chain(
            self.credentials
                .iter()
                .map(|credential| credential.id.as_str()),
        )
    }

    /// Leaves out what `done` names.
    pub fn without(mut self, done: &std::collections::BTreeSet<String>) -> Self {
        self.nodes.retain(|node| !done.contains(&node.id));
        self.servers
            .retain(|server| !done.contains(&server.node_id));
        self.credentials
            .retain(|credential| !done.contains(&credential.id));
        self
    }
}

/// A column's name, as SQLite lists a table's columns.
#[derive(diesel::QueryableByName)]
struct ColumnRow {
    #[diesel(sql_type = diesel::sql_types::Text)]
    name: String,
}

#[derive(diesel::QueryableByName)]
struct NodeRow {
    #[diesel(sql_type = diesel::sql_types::Text)]
    id: String,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    parent_id: Option<String>,
    #[diesel(sql_type = diesel::sql_types::Text)]
    kind: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    name: String,
    #[diesel(sql_type = diesel::sql_types::Integer)]
    sort_order: i32,
}

#[derive(diesel::QueryableByName)]
struct ServerRow {
    #[diesel(sql_type = diesel::sql_types::Text)]
    node_id: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    host: String,
    #[diesel(sql_type = diesel::sql_types::Integer)]
    port: i32,
    #[diesel(sql_type = diesel::sql_types::Text)]
    username: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    auth_type: String,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    key_path: Option<String>,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    startup_command: Option<String>,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    notes: Option<String>,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    credential_id: Option<String>,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    zmx_session: Option<String>,
}

#[derive(diesel::QueryableByName)]
struct CredentialRow {
    #[diesel(sql_type = diesel::sql_types::Text)]
    id: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    label: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    username: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    kind: String,
    #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
    key_path: Option<String>,
}

/// The columns of `table`; none when the database has no such table.
fn columns_of(
    conn: &mut diesel::sqlite::SqliteConnection,
    table: &str,
) -> diesel::QueryResult<HashSet<String>> {
    use diesel::RunQueryDsl as _;
    let rows: Vec<ColumnRow> =
        diesel::sql_query(format!("SELECT name FROM pragma_table_info('{table}')")).load(conn)?;
    Ok(rows.into_iter().map(|row| row.name).collect())
}

/// `column` as a query selects it: itself where the table has it, otherwise `fallback` under
/// its name.
fn column_or(columns: &HashSet<String>, column: &str, fallback: &str) -> String {
    if columns.contains(column) {
        column.to_string()
    } else {
        format!("{fallback} AS {column}")
    }
}

/// Reads what the earlier SSH manager stored in the application's database, or the original
/// Zap in a database imported from it: the tables `ssh_nodes`, `ssh_servers` and
/// `ssh_onekey_credentials`. A database from before one of the tables or columns existed gives
/// what it has; a row with a value this program does not know is left out.
pub fn read_legacy_hosts(
    conn: &mut diesel::sqlite::SqliteConnection,
) -> diesel::QueryResult<LegacyHosts> {
    use diesel::RunQueryDsl as _;

    let mut legacy = LegacyHosts::default();
    let server_columns = columns_of(conn, "ssh_servers")?;
    if columns_of(conn, "ssh_nodes")?.is_empty() || server_columns.is_empty() {
        return Ok(legacy);
    }

    let nodes: Vec<NodeRow> = diesel::sql_query(
        "SELECT id, parent_id, kind, name, sort_order FROM ssh_nodes \
         ORDER BY parent_id, sort_order",
    )
    .load(conn)?;
    for row in nodes {
        let Some(kind) = NodeKind::parse(&row.kind) else {
            log::warn!(
                "ssh profiles: an earlier host of unknown kind {:?}",
                row.kind
            );
            continue;
        };
        legacy.nodes.push(SshNode {
            id: row.id,
            parent_id: row.parent_id,
            kind,
            name: row.name,
            sort_order: row.sort_order,
            created_at: Default::default(),
            updated_at: Default::default(),
            is_collapsed: false,
        });
    }

    let servers: Vec<ServerRow> = diesel::sql_query(format!(
        "SELECT node_id, host, port, username, auth_type, key_path, {}, {}, {}, {} \
         FROM ssh_servers",
        column_or(&server_columns, "startup_command", "NULL"),
        column_or(&server_columns, "notes", "NULL"),
        column_or(&server_columns, "credential_id", "NULL"),
        column_or(&server_columns, "zmx_session", "NULL"),
    ))
    .load(conn)?;
    for row in servers {
        let (Some(auth_type), Ok(port)) =
            (AuthType::parse(&row.auth_type), u16::try_from(row.port))
        else {
            log::warn!(
                "ssh profiles: an earlier host with authentication {:?} and port {}",
                row.auth_type,
                row.port
            );
            continue;
        };
        legacy.servers.push(SshServerInfo {
            node_id: row.node_id,
            host: row.host,
            port,
            username: row.username,
            auth_type,
            key_path: row.key_path,
            credential_id: row.credential_id,
            startup_command: row.startup_command,
            zmx_session: row.zmx_session,
            notes: row.notes,
            last_connected_at: None,
        });
    }

    let credential_columns = columns_of(conn, "ssh_onekey_credentials")?;
    if !credential_columns.is_empty() {
        let credentials: Vec<CredentialRow> = diesel::sql_query(format!(
            "SELECT id, label, username, {}, {} FROM ssh_onekey_credentials",
            column_or(&credential_columns, "kind", "'password'"),
            column_or(&credential_columns, "key_path", "NULL"),
        ))
        .load(conn)?;
        for row in credentials {
            let Some(kind) = OneKeyCredentialKind::parse(&row.kind) else {
                log::warn!(
                    "ssh profiles: an earlier credential of unknown kind {:?}",
                    row.kind
                );
                continue;
            };
            legacy.credentials.push(SshOneKeyCredential {
                id: row.id,
                label: row.label,
                username: row.username,
                kind,
                key_path: row.key_path,
                created_at: Default::default(),
                updated_at: Default::default(),
            });
        }
    }
    Ok(legacy)
}

/// Adds the earlier hosts to `document`: a folder becomes a group and a server a profile, both
/// under the id they had, so that the secrets stored under those ids in the keychain stay
/// theirs. What `document` already holds under an id is left as it is, so running it again
/// changes nothing. `local_user` is the login ssh used for a server stored without a user.
pub fn migrate_legacy_hosts(
    document: &mut ProfilesDocument,
    legacy: &LegacyHosts,
    local_user: &str,
) {
    let folders: HashSet<&str> = legacy
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Folder)
        .map(|node| node.id.as_str())
        .collect();
    let parent_of = |node: &SshNode| {
        node.parent_id
            .as_deref()
            .filter(|parent| folders.contains(parent))
            .unwrap_or_default()
            .to_string()
    };

    for credential in &legacy.credentials {
        if document.credential(&credential.id).is_some() {
            continue;
        }
        document.credentials.push(SharedCredential {
            id: credential.id.clone(),
            label: credential.label.clone(),
            username: credential.username.clone(),
            kind: match credential.kind {
                OneKeyCredentialKind::Password => CredentialKind::Password,
                OneKeyCredentialKind::Key => CredentialKind::Key,
            },
            key_path: credential.key_path.clone().unwrap_or_default(),
        });
    }

    for node in legacy
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Folder)
    {
        if document.group(&node.id).is_some() {
            continue;
        }
        document.groups.push(ProfileGroup {
            id: node.id.clone(),
            name: node.name.clone(),
            parent: parent_of(node),
            ..Default::default()
        });
    }

    for node in legacy
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Server)
    {
        if document.profile(&node.id).is_some() {
            continue;
        }
        let Some(server) = legacy
            .servers
            .iter()
            .find(|server| server.node_id == node.id)
        else {
            continue;
        };
        let user = if server.username.is_empty() {
            local_user
        } else {
            &server.username
        };
        let mut settings = ProfileSettings {
            host: Some(server.host.clone()),
            port: Some(server.port),
            user: Some(user.to_string()),
            ..Default::default()
        };
        match server.auth_type {
            AuthType::Password => settings.auth = Some(AuthMethod::Password),
            AuthType::Key => {
                settings.auth = Some(AuthMethod::PublicKey);
                if let Some(key) = server.key_path.as_ref().filter(|key| !key.is_empty()) {
                    settings.private_keys = Some(vec![key.clone()]);
                }
            }
            AuthType::OneKey => settings.credential = server.credential_id.clone(),
        }
        if let Some(command) = server
            .startup_command
            .as_ref()
            .filter(|command| !command.trim().is_empty())
        {
            // A script that expects nothing is typed as soon as the shell is open.
            settings.scripts = Some(vec![LoginScript {
                send: command.clone(),
                ..Default::default()
            }]);
        }
        settings.zmx_session = server
            .zmx_session
            .clone()
            .filter(|session| !session.is_empty());
        settings.notes = server.notes.clone().filter(|notes| !notes.is_empty());
        let group = parent_of(node);
        settings.strip_inherited(&document.inherited(&group, false, false));
        document.profiles.push(Profile {
            id: node.id.clone(),
            name: node.name.clone(),
            group,
            settings,
            ..Default::default()
        });
    }
}

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod tests;
