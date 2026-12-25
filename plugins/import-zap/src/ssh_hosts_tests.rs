// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use serde_json::json;

use super::*;
use crate::test_support::Home;

fn hosts() -> serde_json::Value {
    json!({
        "ssh_nodes": [
            {"rowid": 1, "id": "f1", "parent_id": null, "kind": "folder", "name": "prod"},
            {"rowid": 2, "id": "f2", "parent_id": "f1", "kind": "folder", "name": "eu"},
            {"rowid": 3, "id": "s1", "parent_id": "f2", "kind": "server", "name": "web"},
            {"rowid": 4, "id": "s2", "parent_id": null, "kind": "server", "name": "db"},
            {"rowid": 5, "id": "s3", "parent_id": "gone", "kind": "server", "name": "ops"},
            {"rowid": 6, "id": "s4", "parent_id": null, "kind": "server", "name": "no row"},
            {"rowid": 7, "id": "x1", "parent_id": null, "kind": "gadget", "name": "unknown"},
        ],
        "ssh_servers": [
            {"rowid": 1, "node_id": "s1", "host": "web.lan", "port": 22, "username": "deploy",
             "auth_type": "password", "key_path": null},
            {"rowid": 2, "node_id": "s2", "host": "db.lan", "port": 2222, "username": "",
             "auth_type": "key", "key_path": "/keys/id", "startup_command": "cd /srv",
             "notes": "the \"database\"\nof all", "credential_id": null, "zmx_session": "main"},
            {"rowid": 3, "node_id": "s3", "host": "ops.lan", "port": 22, "username": "",
             "auth_type": "onekey", "key_path": null, "startup_command": " ", "notes": "",
             "credential_id": "c1", "zmx_session": ""},
        ],
        "ssh_onekey_credentials": [
            {"rowid": 1, "id": "c1", "label": "ops", "username": "ops", "kind": "key",
             "key_path": "/keys/ops"},
        ],
    })
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn names(directory: PathBuf) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

const DB_PROFILE: &str = r#"id = "s2"
name = "db"
host = "db.lan"
port = 2222
user = "me"
auth = "public-key"
private_keys = ["/keys/id"]
zmx_session = "main"
notes = """
the "database"
of all"""

[[scripts]]
expect = ""
send = "cd /srv"
"#;

#[test]
fn folders_become_groups_and_servers_profiles_under_their_ids() {
    let home = Home::new();
    assert_eq!(home.run(2, &hosts()), Ok(serde_json::Value::Null));

    let ssh = home.config().join("ssh");
    assert_eq!(names(home.config()), ["ssh"]);
    // The server without a row has nothing to connect to.
    assert_eq!(names(ssh.join("profiles")), ["db", "ops", "web"]);
    assert_eq!(
        read(ssh.join("manager.toml")),
        "[[credentials]]\nid = \"c1\"\nlabel = \"ops\"\nusername = \"ops\"\nkind = \"key\"\n\
         key_path = \"/keys/ops\"\n\n[[groups]]\nid = \"f1\"\nname = \"prod\"\n\n[[groups]]\n\
         id = \"f2\"\nname = \"eu\"\nparent = \"f1\"\n"
    );
    assert_eq!(
        read(ssh.join("profiles/web/profile.toml")),
        "id = \"s1\"\nname = \"web\"\ngroup = \"f2\"\nhost = \"web.lan\"\nuser = \"deploy\"\n\
         auth = \"password\"\n"
    );
    assert_eq!(read(ssh.join("profiles/db/profile.toml")), DB_PROFILE);
    // Its folder no longer exists: the profile is in no group.
    assert_eq!(
        read(ssh.join("profiles/ops/profile.toml")),
        "id = \"s3\"\nname = \"ops\"\nhost = \"ops.lan\"\nuser = \"me\"\ncredential = \"c1\"\n"
    );
    assert_eq!(
        read(home.state().join(STATE_FILE)),
        "migrated = [\"c1\", \"f1\", \"f2\", \"s1\", \"s2\", \"s3\"]\n"
    );
}

#[test]
fn each_host_moves_the_progress() {
    let home = Home::new();
    home.run(2, &hosts()).unwrap();
    let said = home.said.take();
    assert!(said.is_sorted(), "{said:?}");
    assert_eq!(
        (said[0], said[said.len() - 1]),
        (0, crate::migrations::STEP_SIZE)
    );
    // At least one figure for each of the three servers written.
    assert!(said.len() > 4, "{said:?}");
}

#[test]
fn the_first_version_of_the_tables_has_no_later_columns() {
    let home = Home::new();
    home.run(
        2,
        &json!({
            "ssh_nodes": [
                {"rowid": 1, "id": "s1", "parent_id": null, "kind": "server", "name": "web"}],
            "ssh_servers": [
                {"rowid": 1, "node_id": "s1", "host": "web.lan", "port": 22, "username": "root",
                 "auth_type": "password", "key_path": null}],
        }),
    )
    .unwrap();
    // The user every profile has by itself is not written.
    assert_eq!(
        read(home.config().join("ssh/profiles/web/profile.toml")),
        "id = \"s1\"\nname = \"web\"\nhost = \"web.lan\"\nauth = \"password\"\n"
    );
}

#[test]
fn a_database_without_hosts_writes_nothing() {
    for tables in [json!({}), json!({"ssh_nodes": [], "ssh_servers": []})] {
        let home = Home::new();
        home.run(2, &tables).unwrap();
        assert!(names(home.config()).is_empty());
        assert_eq!(names(home.state()), ["plugins"]);
    }
}

#[test]
fn hosts_are_added_to_the_profiles_that_are_there() {
    let home = Home::new();
    let ssh = home.config().join("ssh");
    let manager = "# mine\ngroups = [{ id = \"f2\", name = \"europe\", defaults = { user = \
                   \"deploy\", port = 2200 } }]\n\n[defaults]\nauth = \"password\"\n";
    std::fs::create_dir_all(ssh.join("profiles/Web")).unwrap();
    std::fs::write(ssh.join("manager.toml"), manager).unwrap();
    std::fs::write(ssh.join("profiles/Web/profile.toml"), "id = \"other\"\n").unwrap();
    std::fs::create_dir_all(ssh.join("profiles/base")).unwrap();
    let renamed = "id = \"s2\"\nname = \"base\"\n";
    std::fs::write(ssh.join("profiles/base/profile.toml"), renamed).unwrap();
    std::fs::write(
        home.state().join(STATE_FILE),
        "[collapsed]\nf2 = true\n\n[[recent]]\nid = \"other\"\n",
    )
    .unwrap();

    home.run(2, &hosts()).unwrap();
    assert_eq!(names(home.config()), ["ssh"]);
    assert_eq!(names(ssh.join("profiles")), ["Web", "base", "ops", "web-2"]);
    assert_eq!(read(ssh.join("profiles/base/profile.toml")), renamed);
    // It says what it does not inherit from its group and the defaults, and nothing else.
    assert_eq!(
        read(ssh.join("profiles/web-2/profile.toml")),
        "id = \"s1\"\nname = \"web\"\ngroup = \"f2\"\nhost = \"web.lan\"\nport = 22\n"
    );
    let manager = read(ssh.join("manager.toml"));
    assert!(manager.starts_with("# mine\ngroups = [{ id = \"f2\", name = \"europe\""));
    let manager: DocumentMut = manager.parse().unwrap();
    assert_eq!(tables(&manager, "groups").len(), 2);
    let state: DocumentMut = read(home.state().join(STATE_FILE)).parse().unwrap();
    assert_eq!(state["collapsed"]["f2"].as_bool(), Some(true));
    assert_eq!(state["recent"][0]["id"].as_str(), Some("other"));
    assert_eq!(migrated_ids(&state).unwrap().len(), 6);
}

#[test]
fn what_was_taken_before_and_deleted_since_does_not_come_back() {
    let home = Home::new();
    std::fs::write(
        home.state().join(STATE_FILE),
        "migrated = [\"c1\", \"f1\", \"f2\", \"s1\", \"s3\"]\n",
    )
    .unwrap();
    home.run(2, &hosts()).unwrap();
    assert_eq!(names(home.config().join("ssh/profiles")), ["db"]);
    assert_eq!(read(home.config().join("ssh/manager.toml")), "");

    std::fs::remove_dir_all(home.config().join("ssh")).unwrap();
    home.run(2, &hosts()).unwrap();
    assert!(names(home.config()).is_empty());
}

#[test]
fn a_run_that_was_stopped_is_completed_by_the_next() {
    let whole = Home::new();
    whole.run(2, &hosts()).unwrap();
    let ssh = whole.config().join("ssh");
    let state = whole.state().join(STATE_FILE);

    // Before anything was moved into place.
    let half = whole.config().join(UNFINISHED_DIRECTORY);
    std::fs::rename(&ssh, &half).unwrap();
    std::fs::write(half.join("profiles/db/profile.toml"), "id = ").unwrap();
    std::fs::remove_file(&state).unwrap();
    whole.run(2, &hosts()).unwrap();
    assert_eq!(names(whole.config()), ["ssh"]);
    assert_eq!(read(ssh.join("profiles/db/profile.toml")), DB_PROFILE);

    // Between the moves into a directory that was there, and before the ids were noted.
    std::fs::create_dir_all(half.join("profiles")).unwrap();
    std::fs::rename(ssh.join("profiles/db"), half.join("profiles/db")).unwrap();
    std::fs::remove_file(&state).unwrap();
    whole.run(2, &hosts()).unwrap();
    assert_eq!(names(whole.config()), ["ssh"]);
    assert_eq!(names(ssh.join("profiles")), ["db", "ops", "web"]);
    assert_eq!(
        tables(&read(ssh.join("manager.toml")).parse().unwrap(), "groups").len(),
        2
    );
    assert!(state.exists());
}

#[test]
fn nothing_is_written_while_a_file_it_goes_into_cannot_be_read() {
    // The single file, which migration 1 could not convert.
    let home = Home::new();
    std::fs::write(home.config().join(SINGLE_FILE), "[[").unwrap();
    let error = home.run(2, &hosts()).unwrap_err();
    assert_eq!(error, "ssh-profiles.toml has to be converted first");
    assert_eq!(names(home.config()), [SINGLE_FILE]);

    for (file, text, expected) in [
        (
            "manager.toml",
            "a = 1\npassword = hunter2 b\n",
            "manager.toml, line 2: ",
        ),
        (
            "manager.toml",
            "groups = 3\n",
            "groups is not a list of tables",
        ),
        (STATE_FILE, "migrated = 3\n", "migrated is not a list"),
    ] {
        let home = Home::new();
        let ssh = home.config().join("ssh");
        std::fs::create_dir_all(ssh.join("profiles")).unwrap();
        let path = if file == STATE_FILE {
            home.state().join(file)
        } else {
            ssh.join(file)
        };
        std::fs::write(&path, text).unwrap();
        let error = home.run(2, &hosts()).unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains("hunter2"), "{error}");
        assert_eq!(read(path), text);
        assert!(names(ssh.join("profiles")).is_empty());
        assert_eq!(names(home.config()), ["ssh"]);
    }
}

#[test]
fn an_import_copies_the_secrets_of_the_hosts_once() {
    let mut home = Home::new();
    home.secrets = ["s1:password", "s2:root_password", "c1:onekey_password"]
        .map(|key| format!("zap.ssh/{key}"))
        .to_vec();
    home.secrets.push("zap.ssh/s4:password".to_owned());
    // An update asks the keychain nothing.
    home.run(2, &hosts()).unwrap();
    assert!(home.copied.borrow().is_empty());

    note_import(&home.work_dir()).unwrap();
    home.keychain_error = Some("the keychain is locked".to_owned());
    let error = home.run(2, &hosts()).unwrap_err();
    assert_eq!(
        error,
        "the passwords saved in Zap can't be copied: the keychain is locked"
    );
    home.keychain_error = None;
    home.run(2, &hosts()).unwrap();
    let mut copied = home.copied.take();
    copied.sort();
    assert_eq!(
        copied,
        [
            "zap.ssh/c1:onekey_password",
            "zap.ssh/s1:password",
            "zap.ssh/s2:root_password",
        ]
    );
    home.run(2, &hosts()).unwrap();
    assert!(home.copied.borrow().is_empty());
}

/// Servers `ids` that log in with the key at `path`, and the shared credential `c1` with it.
fn hosts_with_one_key(ids: &[&str], path: &str) -> serde_json::Value {
    let mut nodes = Vec::new();
    let mut servers = Vec::new();
    for (order, id) in ids.iter().enumerate() {
        nodes.push(
            json!({"id": id, "parent_id": null, "kind": "server", "name": id,
                          "sort_order": order}),
        );
        servers.push(
            json!({"node_id": id, "host": id, "port": 22, "username": "me",
                            "auth_type": "key", "key_path": path}),
        );
    }
    json!({
        "ssh_nodes": nodes,
        "ssh_servers": servers,
        "ssh_onekey_credentials": [
            {"id": "c1", "label": "ops", "username": "ops", "kind": "key", "key_path": path},
        ],
    })
}

#[test]
fn an_imported_passphrase_goes_to_the_key_and_the_first_one_does() {
    let mut home = Home::new();
    home.secrets = ["a:passphrase", "b:passphrase"]
        .map(|key| format!("zap.ssh/{key}"))
        .to_vec();
    note_import(&home.work_dir()).unwrap();
    home.run(2, &hosts_with_one_key(&["a", "b"], "~/.ssh/id"))
        .unwrap();
    // The credential goes first, and once a host had one, no other is asked for.
    assert_eq!(
        *home.passphrases_asked_for.borrow(),
        ["zap.ssh/c1 for ~/.ssh/id", "zap.ssh/a for ~/.ssh/id"]
    );
    assert!(home.copied.borrow().is_empty());
}

#[test]
fn a_host_without_a_key_path_brings_no_passphrase() {
    let mut home = Home::new();
    home.secrets = vec!["zap.ssh/a:passphrase".to_owned()];
    note_import(&home.work_dir()).unwrap();
    home.run(2, &hosts_with_one_key(&["a"], "")).unwrap();
    assert!(home.passphrases_asked_for.borrow().is_empty());
    assert!(home.copied.borrow().is_empty());
}

#[test]
fn a_profile_that_names_another_key_by_now_brings_no_passphrase() {
    let home = Home::new();
    let hosts = hosts_with_one_key(&["a"], "/keys/old");
    home.run(2, &hosts).unwrap();
    for file in ["manager.toml", "profiles/a/profile.toml"] {
        let path = home.config().join("ssh").join(file);
        std::fs::write(&path, read(path.clone()).replace("/keys/old", "/keys/new")).unwrap();
    }
    note_import(&home.work_dir()).unwrap();
    home.run(2, &hosts).unwrap();
    assert!(home.passphrases_asked_for.borrow().is_empty());
}

#[test]
fn macos_has_directories_of_its_own() {
    let home = Home::new();
    std::fs::remove_dir_all(home.path().join(".config")).unwrap();
    std::fs::rename(home.path().join(".local"), home.path().join("elsewhere")).unwrap();
    let state = home.path().join(STATE_DIRECTORIES[1]);
    std::fs::create_dir_all(&state).unwrap();
    std::fs::create_dir_all(home.path().join(".zap-ng")).unwrap();
    home.run(2, &hosts()).unwrap();
    assert_eq!(names(home.path().join(".zap-ng")), ["ssh"]);
    assert_eq!(names(state), [STATE_FILE]);
}
