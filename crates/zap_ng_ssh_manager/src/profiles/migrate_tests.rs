// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use chrono::NaiveDateTime;

use super::*;

fn node(id: &str, parent: Option<&str>, kind: NodeKind, name: &str) -> SshNode {
    SshNode {
        id: id.into(),
        parent_id: parent.map(str::to_string),
        kind,
        name: name.into(),
        sort_order: 0,
        created_at: NaiveDateTime::default(),
        updated_at: NaiveDateTime::default(),
        is_collapsed: false,
    }
}

fn server(id: &str, host: &str, user: &str, auth: AuthType) -> SshServerInfo {
    let mut server = SshServerInfo::new_default(id.into());
    server.host = host.into();
    server.username = user.into();
    server.auth_type = auth;
    server
}

fn legacy() -> LegacyHosts {
    let mut key = server("s2", "db.lan", "", AuthType::Key);
    key.key_path = Some("/keys/id".into());
    key.port = 2222;
    key.startup_command = Some("cd /srv".into());
    key.zmx_session = Some("main".into());
    key.notes = Some("the database".into());
    let mut shared = server("s3", "ops.lan", "", AuthType::OneKey);
    shared.credential_id = Some("c1".into());
    LegacyHosts {
        nodes: vec![
            node("f1", None, NodeKind::Folder, "prod"),
            node("f2", Some("f1"), NodeKind::Folder, "eu"),
            node("s1", Some("f2"), NodeKind::Server, "web"),
            node("s2", None, NodeKind::Server, "db"),
            node("s3", Some("gone"), NodeKind::Server, "ops"),
            node("s4", None, NodeKind::Server, "no-row"),
        ],
        servers: vec![
            server("s1", "web.lan", "deploy", AuthType::Password),
            key,
            shared,
        ],
        credentials: vec![SshOneKeyCredential {
            id: "c1".into(),
            label: "ops".into(),
            username: "ops".into(),
            kind: OneKeyCredentialKind::Key,
            key_path: Some("/keys/ops".into()),
            created_at: NaiveDateTime::default(),
            updated_at: NaiveDateTime::default(),
        }],
    }
}

#[test]
fn folders_become_groups_and_servers_profiles_under_their_ids() {
    let mut document = ProfilesDocument::default();
    migrate_legacy_hosts(&mut document, &legacy(), "me");
    assert_eq!(
        document
            .group("f2")
            .map(|g| (g.name.as_str(), g.parent.as_str())),
        Some(("eu", "f1"))
    );
    let web = document.resolve(document.profile("s1").unwrap());
    assert_eq!((web.name.as_str(), web.group.as_str()), ("web", "f2"));
    assert_eq!(
        (web.settings.host.as_str(), web.settings.user.as_str()),
        ("web.lan", "deploy")
    );
    assert_eq!(web.settings.auth, AuthMethod::Password);
    // A server whose row is missing has nothing to connect to.
    assert!(document.profile("s4").is_none());
}

#[test]
fn a_key_server_keeps_its_key_command_session_and_notes() {
    let mut document = ProfilesDocument::default();
    migrate_legacy_hosts(&mut document, &legacy(), "me");
    let db = document.resolve(document.profile("s2").unwrap());
    assert_eq!(db.settings.auth, AuthMethod::PublicKey);
    assert_eq!(db.settings.private_keys, ["/keys/id"]);
    assert_eq!(db.settings.port, 2222);
    assert_eq!(db.settings.user, "me");
    assert_eq!(db.settings.scripts.len(), 1);
    assert_eq!(
        (
            db.settings.scripts[0].expect.as_str(),
            db.settings.scripts[0].send.as_str()
        ),
        ("", "cd /srv")
    );
    assert_eq!(db.settings.zmx_session, "main");
    assert_eq!(db.settings.notes, "the database");
}

#[test]
fn a_shared_credential_is_carried_over_and_stays_referenced() {
    let mut document = ProfilesDocument::default();
    migrate_legacy_hosts(&mut document, &legacy(), "me");
    let credential = document.credential("c1").unwrap();
    assert_eq!(
        (credential.kind, credential.key_path.as_str()),
        (CredentialKind::Key, "/keys/ops")
    );
    let ops = document.resolve(document.profile("s3").unwrap());
    assert_eq!(ops.settings.credential, "c1");
    // Its folder no longer exists: the profile is in no group.
    assert_eq!(ops.group, "");
}

#[test]
fn only_what_differs_from_the_defaults_is_stored() {
    let mut document = ProfilesDocument::default();
    migrate_legacy_hosts(&mut document, &legacy(), "root");
    let web = document.profile("s1").unwrap();
    assert_eq!(web.settings.port, None);
    assert_eq!(document.profile("s2").unwrap().settings.user, None);
}

#[test]
fn migrating_again_changes_nothing() {
    let mut document = ProfilesDocument::default();
    migrate_legacy_hosts(&mut document, &legacy(), "me");
    let mut renamed = document.profile("s1").unwrap().clone();
    renamed.name = "renamed".into();
    document.write_profile(renamed);
    let before = document.clone();
    migrate_legacy_hosts(&mut document, &legacy(), "me");
    assert_eq!(document, before);
}

fn database(schema_and_rows: &str) -> diesel::sqlite::SqliteConnection {
    use diesel::connection::SimpleConnection as _;
    use diesel::Connection as _;
    let mut conn = diesel::sqlite::SqliteConnection::establish(":memory:").unwrap();
    conn.batch_execute(schema_and_rows).unwrap();
    conn
}

/// The tables as the last version of the earlier SSH manager had them.
const LATEST_TABLES: &str = r#"
CREATE TABLE ssh_nodes (
  id TEXT PRIMARY KEY NOT NULL,
  parent_id TEXT,
  kind TEXT NOT NULL,
  name TEXT NOT NULL,
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  is_collapsed BOOLEAN NOT NULL DEFAULT 0
);
CREATE TABLE ssh_onekey_credentials (
  id TEXT PRIMARY KEY NOT NULL,
  label TEXT NOT NULL,
  username TEXT NOT NULL DEFAULT '',
  created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  kind TEXT NOT NULL DEFAULT 'password',
  key_path TEXT DEFAULT NULL
);
CREATE TABLE ssh_servers (
  node_id TEXT PRIMARY KEY NOT NULL,
  host TEXT NOT NULL,
  port INTEGER NOT NULL DEFAULT 22,
  username TEXT NOT NULL DEFAULT '',
  auth_type TEXT NOT NULL DEFAULT 'password',
  key_path TEXT,
  startup_command TEXT DEFAULT NULL,
  notes TEXT DEFAULT NULL,
  last_connected_at TIMESTAMP,
  credential_id TEXT,
  zmx_session TEXT DEFAULT NULL
);
"#;

#[test]
fn the_earlier_tables_are_read_with_every_column() {
    let mut conn = database(&format!(
        "{LATEST_TABLES}
        INSERT INTO ssh_nodes (id, parent_id, kind, name, sort_order) VALUES
            ('f1', NULL, 'folder', 'prod', 0),
            ('s1', 'f1', 'server', 'web', 1),
            ('s2', 'f1', 'server', 'db', 0),
            ('x1', NULL, 'gadget', 'unknown', 0);
        INSERT INTO ssh_onekey_credentials (id, label, username, kind, key_path) VALUES
            ('c1', 'ops', 'ops', 'key', '/keys/ops');
        INSERT INTO ssh_servers
            (node_id, host, port, username, auth_type, key_path, startup_command, notes,
             credential_id, zmx_session)
        VALUES
            ('s1', 'web.lan', 2222, 'deploy', 'key', '/keys/id', 'cd /srv', 'the web', NULL,
             'main'),
            ('s2', 'db.lan', 22, '', 'onekey', NULL, NULL, NULL, 'c1', NULL);"
    ));
    let legacy = read_legacy_hosts(&mut conn).unwrap();

    // A row of a kind this program does not know is left out; the others come by folder
    // and place.
    let ids: Vec<&str> = legacy.nodes.iter().map(|node| node.id.as_str()).collect();
    assert_eq!(ids, ["f1", "s2", "s1"]);
    assert_eq!(legacy.nodes[0].kind, NodeKind::Folder);
    assert_eq!(legacy.nodes[2].parent_id.as_deref(), Some("f1"));

    let web = legacy.servers.iter().find(|s| s.node_id == "s1").unwrap();
    assert_eq!(
        (web.host.as_str(), web.port, web.username.as_str()),
        ("web.lan", 2222, "deploy")
    );
    assert_eq!(web.auth_type, AuthType::Key);
    assert_eq!(web.key_path.as_deref(), Some("/keys/id"));
    assert_eq!(web.startup_command.as_deref(), Some("cd /srv"));
    assert_eq!(web.notes.as_deref(), Some("the web"));
    assert_eq!(web.zmx_session.as_deref(), Some("main"));
    let db = legacy.servers.iter().find(|s| s.node_id == "s2").unwrap();
    assert_eq!(db.auth_type, AuthType::OneKey);
    assert_eq!(db.credential_id.as_deref(), Some("c1"));

    assert_eq!(legacy.credentials.len(), 1);
    assert_eq!(legacy.credentials[0].kind, OneKeyCredentialKind::Key);
    assert_eq!(legacy.credentials[0].key_path.as_deref(), Some("/keys/ops"));

    // What was read migrates as what the earlier manager handed over did.
    let mut document = ProfilesDocument::default();
    migrate_legacy_hosts(&mut document, &legacy, "me");
    assert_eq!(document.profile("s1").unwrap().group, "f1");
    assert_eq!(
        document
            .resolve(document.profile("s2").unwrap())
            .settings
            .credential,
        "c1"
    );
}

#[test]
fn the_first_version_of_the_tables_is_read_without_the_later_columns() {
    let mut conn = database(
        "CREATE TABLE ssh_nodes (
            id TEXT PRIMARY KEY NOT NULL, parent_id TEXT, kind TEXT NOT NULL,
            name TEXT NOT NULL, sort_order INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE ssh_servers (
            node_id TEXT PRIMARY KEY NOT NULL, host TEXT NOT NULL,
            port INTEGER NOT NULL DEFAULT 22, username TEXT NOT NULL DEFAULT '',
            auth_type TEXT NOT NULL DEFAULT 'password', key_path TEXT,
            last_connected_at TIMESTAMP);
        INSERT INTO ssh_nodes (id, kind, name) VALUES ('s1', 'server', 'web');
        INSERT INTO ssh_servers (node_id, host) VALUES ('s1', 'web.lan');",
    );
    let legacy = read_legacy_hosts(&mut conn).unwrap();
    assert_eq!(legacy.nodes.len(), 1);
    let web = &legacy.servers[0];
    assert_eq!((web.host.as_str(), web.port), ("web.lan", 22));
    assert_eq!(web.auth_type, AuthType::Password);
    assert_eq!(web.startup_command, None);
    assert_eq!(web.zmx_session, None);
    assert_eq!(web.credential_id, None);
    assert!(legacy.credentials.is_empty());
}

#[test]
fn a_database_without_the_tables_holds_no_earlier_hosts() {
    let mut conn = database("CREATE TABLE panels (id INTEGER PRIMARY KEY);");
    let legacy = read_legacy_hosts(&mut conn).unwrap();
    assert!(legacy.ids().next().is_none());
    assert!(legacy.servers.is_empty());
}
