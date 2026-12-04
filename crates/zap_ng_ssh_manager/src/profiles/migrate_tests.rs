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
