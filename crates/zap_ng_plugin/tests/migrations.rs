// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Runs the migrations of the plugin in `plugins/import-zap`, as built for wasm32-wasip2, on a
//! made-up configuration, and reads the result as ZapNG does. Where that target isn't
//! installed the tests say so and pass.

// Diesel's derive writes the fields so.
#![allow(clippy::redundant_field_names)]

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use diesel::connection::SimpleConnection as _;
use diesel::{Connection as _, QueryableByName, RunQueryDsl as _, SqliteConnection};
use zap_ng_plugin::{
    Database, HostDirs, HostServices, MIGRATE_HOOK, MigrationFailure, Migrations, Plugin,
    PluginHost, run_migrations_again,
};
use zap_ng_ssh_manager::profiles::{
    AuthMethod, CredentialKind, ProfileStore, ProfilesDocument, load_profiles, load_state,
};

mod support;

const PROFILES: &str = include_str!("fixtures/ssh-profiles.toml");

/// The tables as the versions that last used them had them, and hosts in them.
const LATEST_TABLES: &str = include_str!("fixtures/ssh-hosts.sql");

/// The keychain: the secrets Zap saved for SSH hosts, and those copied from there.
#[derive(Default)]
struct Keychain {
    zap: BTreeSet<String>,
    copied: Mutex<BTreeSet<String>>,
}

impl HostServices for Keychain {
    fn read_secret(&self, service: &str, _: &str) -> Result<Option<String>, String> {
        assert_eq!(service, "dev.zap.Zap");
        Ok(None)
    }

    fn write_secret(&self, _: &str, _: &str) -> Result<(), String> {
        panic!("there is no secret to write")
    }

    fn copy_ssh_secret(&self, service: &str, key: &str) -> Result<bool, String> {
        assert_eq!(service, "zap.ssh");
        let there = self.zap.contains(key);
        if there {
            self.copied.lock().unwrap().insert(key.to_owned());
        }
        Ok(there)
    }
}

/// A home directory with an install in it.
struct Install {
    home: tempfile::TempDir,
    plugin: Plugin,
    placed: BTreeMap<String, Option<PathBuf>>,
    keychain: Arc<Keychain>,
    /// How often the plugin was called.
    calls: AtomicUsize,
}

impl Install {
    /// An install in which an earlier version left nothing.
    fn new() -> Option<Self> {
        let home = tempfile::tempdir().unwrap();
        let plugin = support::upgrade_assistant(home.path())?;
        let install = Self {
            home,
            plugin,
            placed: BTreeMap::new(),
            keychain: Arc::default(),
            calls: AtomicUsize::new(0),
        };
        std::fs::create_dir_all(install.config()).unwrap();
        std::fs::create_dir_all(install.state()).unwrap();
        Some(install)
    }

    /// An install whose earlier version left `profiles` as its profiles file.
    fn with_profiles(profiles: &str) -> Option<Self> {
        let install = Self::new()?;
        std::fs::write(install.single_file(), profiles).unwrap();
        Some(install)
    }

    /// An install whose earlier version left a database made by `statements`.
    fn with_database(statements: &str) -> Option<Self> {
        let install = Self::new()?;
        execute(&install.database(), statements);
        Some(install)
    }

    fn state(&self) -> PathBuf {
        self.home.path().join(".local/state/zap-ng")
    }

    fn database(&self) -> PathBuf {
        self.state().join("warp.sqlite")
    }

    fn config(&self) -> PathBuf {
        self.home.path().join(".config/zap-ng")
    }

    fn single_file(&self) -> PathBuf {
        self.config().join("ssh-profiles.toml")
    }

    fn backup(&self) -> PathBuf {
        self.config().join("ssh-profiles.toml.bak")
    }

    fn ssh(&self) -> PathBuf {
        self.config().join("ssh")
    }

    fn work(&self) -> PathBuf {
        self.home.path().join("work")
    }

    fn record(&self) -> String {
        std::fs::read_to_string(self.work().join("import-zap/migrated")).unwrap()
    }

    /// What a start of ZapNG does.
    fn start(&self, is_new_install: bool) -> Vec<MigrationFailure> {
        Migrations::new(&self.plugin, &self.work()).run(
            || is_new_install,
            &Database::at(self.database()),
            |payload| {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.call(MIGRATE_HOOK, payload)
            },
        )
    }

    fn call(&self, hook: &str, payload: &str) -> anyhow::Result<String> {
        PluginHost::new(
            HostDirs {
                home: self.home.path().to_owned(),
                work: self.work(),
                placed: self.placed.clone(),
            },
            self.keychain.clone(),
        )?
        .call(&self.plugin, hook, payload, "", Duration::from_secs(60))
    }

    /// The names in the configuration directory.
    fn configuration(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.config())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn execute(database: &Path, statements: &str) {
    SqliteConnection::establish(&database.to_string_lossy())
        .unwrap()
        .batch_execute(statements)
        .unwrap();
}

#[derive(QueryableByName)]
struct Text {
    #[diesel(sql_type = diesel::sql_types::Text)]
    text: String,
}

/// The texts `query` selects as `text`.
fn select(database: &Path, query: &str) -> Vec<String> {
    let mut conn = SqliteConnection::establish(&database.to_string_lossy()).unwrap();
    let rows: Vec<Text> = diesel::sql_query(query).load(&mut conn).unwrap();
    rows.into_iter().map(|row| row.text).collect()
}

fn by_id(mut document: ProfilesDocument) -> ProfilesDocument {
    document.profiles.sort_by(|a, b| a.id.cmp(&b.id));
    document
}

/// The profiles as the version that kept them in one file read them.
fn read_single_file(text: &str) -> ProfilesDocument {
    by_id(toml::from_str(text).unwrap())
}

/// Every file and directory under `root` with its mode.
fn modes(root: &Path) -> Vec<(PathBuf, u32)> {
    let mut found = vec![(
        root.to_owned(),
        std::fs::metadata(root).unwrap().permissions().mode() & 0o777,
    )];
    if root.is_dir() {
        for entry in std::fs::read_dir(root).unwrap() {
            found.extend(modes(&entry.unwrap().path()));
        }
    }
    found
}

#[test]
fn the_profiles_read_as_before_and_the_old_file_is_kept() {
    let Some(install) = Install::with_profiles(PROFILES) else {
        return;
    };
    assert_eq!(install.start(false), []);

    let before = read_single_file(PROFILES);
    assert_eq!(before.profiles.len(), 10);
    assert_eq!(by_id(load_profiles(&install.ssh()).unwrap()), before);
    assert_eq!(std::fs::read_to_string(install.backup()).unwrap(), PROFILES);
    assert!(!install.single_file().exists());
    assert_eq!(install.record(), "3");
    // What was one private file is nobody else's now either.
    for (path, mode) in modes(&install.ssh()) {
        assert_eq!(mode & 0o077, 0, "{}", path.display());
    }

    // The next start calls nothing.
    assert_eq!(install.start(false), []);
    assert_eq!(install.calls(), 1);
}

#[test]
fn a_profile_changed_later_keeps_the_directory_it_was_given() {
    let Some(install) = Install::with_profiles(PROFILES) else {
        return;
    };
    install.start(false);
    let (mut store, document) = ProfileStore::open(&install.ssh());
    let mut document = document.unwrap();
    let directories = |store: &ProfileStore| -> Vec<Option<PathBuf>> {
        document_ids()
            .iter()
            .map(|id| store.profile_directory(id))
            .collect()
    };
    let before = directories(&store);
    for profile in &mut document.profiles {
        profile.settings.port = Some(2022);
    }
    store.save(&document).unwrap();
    assert_eq!(directories(&store), before);
    assert_eq!(
        by_id(load_profiles(&install.ssh()).unwrap()),
        by_id(document)
    );
}

fn document_ids() -> Vec<String> {
    read_single_file(PROFILES)
        .profiles
        .into_iter()
        .map(|profile| profile.id)
        .collect()
}

#[test]
fn a_file_that_cannot_be_read_stays_and_is_converted_once_repaired() {
    let broken = PROFILES.replace("port = 2222", "port = 22 22");
    let Some(install) = Install::with_profiles(&broken) else {
        return;
    };
    let failures = install.start(false);
    assert_eq!(failures.len(), 1);
    assert_eq!((failures[0].step, failures[0].part.as_str()), (1, "ssh"));
    let line = broken
        .lines()
        .position(|line| line.contains("22 22"))
        .unwrap()
        + 1;
    assert!(
        failures[0]
            .error
            .starts_with(&format!("ssh-profiles.toml, line {line}: ")),
        "{}",
        failures[0].error
    );
    assert_eq!(
        std::fs::read_to_string(install.single_file()).unwrap(),
        broken
    );
    assert!(!install.ssh().exists());
    assert_eq!(install.record(), "0");

    std::fs::write(install.single_file(), PROFILES).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(
        by_id(load_profiles(&install.ssh()).unwrap()),
        read_single_file(PROFILES)
    );
}

#[test]
fn of_processes_starting_together_one_converts_and_every_one_finds_the_result() {
    let Some(install) = Install::with_profiles(PROFILES) else {
        return;
    };
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                assert_eq!(install.start(false), []);
                assert_eq!(load_profiles(&install.ssh()).unwrap().profiles.len(), 10);
            });
        }
    });
    assert_eq!(install.calls(), 1);
}

#[test]
fn an_import_brings_an_earlier_form_that_is_converted_on_the_same_start() {
    let Some(install) = Install::with_profiles(PROFILES) else {
        return;
    };
    // A new install, which has nothing recorded but the newest step.
    std::fs::remove_file(install.single_file()).unwrap();
    assert_eq!(install.start(true), []);
    assert_eq!((install.record().as_str(), install.calls()), ("3", 0));

    run_migrations_again(&install.work(), "import-zap").unwrap();
    std::fs::write(install.single_file(), PROFILES).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(
        by_id(load_profiles(&install.ssh()).unwrap()),
        read_single_file(PROFILES)
    );
    assert_eq!((install.record().as_str(), install.calls()), ("3", 1));
}

#[test]
fn the_configuration_directory_is_converted_where_it_is() {
    let Some(mut install) = Install::with_profiles("") else {
        return;
    };
    std::fs::remove_dir_all(install.config()).unwrap();
    // As XDG_CONFIG_HOME moves it.
    let config = install.home.path().join("dotfiles/zap-ng");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("ssh-profiles.toml"), PROFILES).unwrap();
    install.placed = [(".config/zap-ng".to_owned(), Some(config.clone()))].into();
    assert_eq!(install.start(false), []);
    assert_eq!(
        by_id(load_profiles(&config.join("ssh")).unwrap()),
        read_single_file(PROFILES)
    );
    assert!(!install.config().exists());
}

/// The tables of folders and servers are what every version up to 2026.12.04.1-rc.1 wrote, and
/// the original Zap.
#[test]
fn the_hosts_in_the_database_become_profiles_and_stay_there() {
    let Some(install) = Install::with_database(LATEST_TABLES) else {
        return;
    };
    let rows = "SELECT group_concat(node_id || host) AS text FROM ssh_servers";
    let before = select(&install.database(), rows);
    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "3");

    let document = load_profiles(&install.ssh()).unwrap();
    let ids: BTreeSet<&str> = document
        .profiles
        .iter()
        .map(|profile| profile.id.as_str())
        .collect();
    assert_eq!(ids, ["s1", "s2", "s3"].into());
    assert_eq!(document.group_path("f2"), ["prod", "eu"]);

    let web = document.resolve(document.profile("s1").unwrap());
    assert_eq!((web.name.as_str(), web.group.as_str()), ("web", "f2"));
    assert_eq!(
        (web.settings.host.as_str(), web.settings.user.as_str()),
        ("web.lan", "deploy")
    );
    assert_eq!(web.settings.auth, AuthMethod::Password);

    let db = document.resolve(document.profile("s2").unwrap());
    assert_eq!(db.settings.auth, AuthMethod::PublicKey);
    assert_eq!(db.settings.private_keys, ["/keys/id"]);
    assert_eq!(db.settings.port, 2222);
    // The login ssh uses for a host stored without a user.
    let login = std::env::var("USER").or_else(|_| std::env::var("LOGNAME"));
    assert_eq!(db.settings.user, login.unwrap_or_default());
    assert_eq!(db.settings.scripts.len(), 1);
    assert_eq!(db.settings.scripts[0].send, "cd /srv");
    assert_eq!(db.settings.zmx_session, "main");
    assert_eq!(db.settings.notes, "the \"database\"\nof all");

    let ops = document.resolve(document.profile("s3").unwrap());
    assert_eq!(ops.settings.credential, "c1");
    let credential = document.credential("c1").unwrap();
    assert_eq!(
        (credential.kind, credential.key_path.as_str()),
        (CredentialKind::Key, "/keys/ops")
    );

    for (path, mode) in modes(&install.ssh()) {
        assert_eq!(mode & 0o077, 0, "{}", path.display());
    }
    assert_eq!(select(&install.database(), rows), before);
    // What the application reads of its state is whole, and what it writes back keeps the ids.
    let state_path = install.state().join("ssh-profiles-state.toml");
    let state = load_state(&state_path).unwrap();
    assert_eq!(state.other["migrated"].as_array().unwrap().len(), 6);
    assert!(state.recent.is_empty());
    // An update asks the keychain nothing.
    assert!(install.keychain.copied.lock().unwrap().is_empty());
}

#[test]
fn the_first_version_of_the_tables_becomes_profiles_too() {
    let Some(install) = Install::with_database(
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
    ) else {
        return;
    };
    assert_eq!(install.start(false), []);
    let document = load_profiles(&install.ssh()).unwrap();
    let web = document.resolve(document.profile("s1").unwrap());
    assert_eq!(web.settings.host, "web.lan");
    assert_eq!(web.settings.port, 22);
}

/// 2026.12.14.1 turned the hosts into profiles of the single file by itself, and noted their ids.
#[test]
fn hosts_an_earlier_version_took_itself_are_not_taken_again() {
    let single = "[[profiles]]\nid = \"s1\"\nname = \"renamed\"\n";
    let Some(install) = Install::with_profiles(single) else {
        return;
    };
    execute(&install.database(), LATEST_TABLES);
    std::fs::write(
        install.state().join("ssh-profiles-state.toml"),
        "migrated = [\"c1\", \"f1\", \"f2\", \"s1\", \"s2\", \"s3\"]\n",
    )
    .unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(
        load_profiles(&install.ssh()).unwrap(),
        read_single_file(single)
    );
}

#[test]
fn the_hosts_wait_for_a_profiles_file_that_cannot_be_read() {
    let Some(install) = Install::with_profiles("[[profiles]\n") else {
        return;
    };
    execute(&install.database(), LATEST_TABLES);
    let steps: Vec<u32> = install
        .start(false)
        .iter()
        .map(|failure| failure.step)
        .collect();
    assert_eq!(steps, [1, 2]);
    assert_eq!(install.configuration(), ["ssh-profiles.toml"]);

    std::fs::write(install.single_file(), PROFILES).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(load_profiles(&install.ssh()).unwrap().profiles.len(), 13);
}

#[test]
fn a_database_that_cannot_be_read_is_told_and_tried_again() {
    let Some(install) = Install::with_profiles(PROFILES) else {
        return;
    };
    std::fs::write(install.database(), "damaged ".repeat(200)).unwrap();
    let failures = install.start(false);
    assert_eq!(
        failures
            .iter()
            .map(|failure| (failure.step, failure.part.as_str()))
            .collect::<Vec<_>>(),
        [(2, "ssh"), (3, "left-panel")]
    );
    assert!(failures[0].error.starts_with("the database can't be read"));
    // What needs no database was done.
    assert_eq!(load_profiles(&install.ssh()).unwrap().profiles.len(), 10);
    assert_eq!(install.record(), "1");

    std::fs::remove_file(install.database()).unwrap();
    execute(&install.database(), LATEST_TABLES);
    assert_eq!(install.start(false), []);
    assert_eq!(load_profiles(&install.ssh()).unwrap().profiles.len(), 13);
    assert_eq!(install.record(), "3");
}

#[test]
fn an_import_brings_zaps_hosts_with_their_passwords_and_the_tab_zap_named() {
    let Some(mut install) = Install::new() else {
        return;
    };
    // ZapNG was used before, and one of its hosts deleted.
    execute(&install.database(), LATEST_TABLES);
    assert_eq!(install.start(false), []);
    let (mut store, document) = ProfileStore::open(&install.ssh());
    let mut document = document.unwrap();
    document.delete_profile("s2").unwrap();
    store.save(&document).unwrap();

    install.keychain = Arc::new(Keychain {
        zap: [
            "s1:password",
            "s2:passphrase",
            "c1:passphrase",
            "s9:password",
        ]
        .map(str::to_owned)
        .into(),
        ..Default::default()
    });
    let zap = install.home.path().join(".local/state/zap");
    std::fs::create_dir_all(&zap).unwrap();
    let panel = |tab: &str| {
        format!(r#"{{"left_panel_displayed_tab":"{tab}","pane_group_id":"ZapDrive","width":300}}"#)
    };
    execute(
        &zap.join("warp.sqlite"),
        &format!(
            "PRAGMA journal_mode = WAL; {LATEST_TABLES}
            INSERT INTO ssh_nodes (id, kind, name) VALUES ('s9', 'server', 'new');
            INSERT INTO ssh_servers (node_id, host) VALUES ('s9', 'new.lan');
            CREATE TABLE panels (id INTEGER PRIMARY KEY, tab_id INTEGER, left_panel TEXT);
            INSERT INTO panels (tab_id, left_panel) VALUES (1, '{}'), (2, '{}'), (3, NULL);",
            panel("ZapDrive"),
            panel("FileTree"),
        ),
    );
    run_migrations_again(&install.work(), "import-zap").unwrap();
    let report = install.call("import", r#"{"settings_routes":[]}"#).unwrap();
    assert!(report.contains(r#""errors":[]"#), "{report}");

    assert_eq!(install.start(false), []);
    let document = load_profiles(&install.ssh()).unwrap();
    assert!(document.profile("s9").is_some());
    assert!(document.profile("s2").is_none());
    assert_eq!(
        *install.keychain.copied.lock().unwrap(),
        ["s1:password", "c1:passphrase", "s9:password"]
            .map(str::to_owned)
            .into()
    );
    assert_eq!(
        select(
            &install.database(),
            "SELECT left_panel AS text FROM panels WHERE left_panel IS NOT NULL ORDER BY tab_id"
        ),
        [panel("WarpDrive"), panel("FileTree")]
    );

    // Zap's settings alone, imported again, bring no hosts: the keychain is not asked.
    install.keychain.copied.lock().unwrap().clear();
    run_migrations_again(&install.work(), "import-zap").unwrap();
    install
        .call("import", r#"{"settings_routes":[],"only_settings":true}"#)
        .unwrap();
    assert_eq!(install.start(false), []);
    assert!(install.keychain.copied.lock().unwrap().is_empty());
}

#[test]
fn of_processes_starting_together_one_takes_the_hosts() {
    let Some(install) = Install::with_database(LATEST_TABLES) else {
        return;
    };
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                assert_eq!(install.start(false), []);
                assert_eq!(load_profiles(&install.ssh()).unwrap().profiles.len(), 3);
            });
        }
    });
    assert_eq!(install.calls(), 1);
}
