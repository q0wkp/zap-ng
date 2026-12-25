// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Runs the migrations of the plugin in `plugins/import-zap`, as built for wasm32-wasip2, on a
//! made-up configuration, and reads the result as ZapNG does. Where that target isn't
//! installed the tests say so and pass.

// Diesel's derive writes the fields so.
#![allow(clippy::redundant_field_names)]

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use diesel::connection::SimpleConnection as _;
use diesel::{Connection as _, QueryableByName, RunQueryDsl as _, SqliteConnection};
use zap_ng_plugin::{
    ConfigPaths, Database, FailureCause, HostDirs, HostServices, MIGRATE_HOOK, MigrationFailure,
    Migrations, Plugin, PluginHost, Run, run_migrations_again,
};
use zap_ng_ssh_manager::profiles::askpass::{AskpassReply, AskpassRequest};
use zap_ng_ssh_manager::profiles::{
    AuthMethod, CredentialKind, Launch, Outcome, ProfileStore, ProfilesDocument, Questions,
    import_passphrase, load_profiles, load_state, old_passphrase_slots, passphrase_slot,
};
use zap_ng_ssh_manager::{SecretKind, SshSecretStore, SshSecretStoreError};
use zeroize::Zeroizing;

mod support;

const PROFILES: &str = include_str!("fixtures/ssh-profiles.toml");

/// The tables as the versions that last used them had them, and hosts in them.
const LATEST_TABLES: &str = include_str!("fixtures/ssh-hosts.sql");

/// The tables that hold the agent's profiles, as every version has had them.
const OBJECT_TABLES: &str = "
    CREATE TABLE generic_string_objects (id INTEGER PRIMARY KEY NOT NULL, data TEXT NOT NULL);
    CREATE TABLE object_metadata (
        id INTEGER PRIMARY KEY NOT NULL, is_pending BOOLEAN NOT NULL DEFAULT 0,
        object_type TEXT NOT NULL, server_id TEXT, client_id TEXT,
        shareable_object_id INTEGER NOT NULL);";

/// The secrets of one service of the keychain, by account.
type Secrets = BTreeMap<String, String>;

/// One service of the keychain.
#[derive(Clone, Default)]
struct Service(Arc<Mutex<Secrets>>);

impl Service {
    fn with(accounts: &[&str]) -> Self {
        let service = Self::default();
        for account in accounts {
            service.put(account, &format!("secret of {account}"));
        }
        service
    }

    fn put(&self, account: &str, secret: &str) {
        let mut secrets = self.0.lock().unwrap();
        secrets.insert(account.to_owned(), secret.to_owned());
    }

    fn secrets(&self) -> Secrets {
        self.0.lock().unwrap().clone()
    }

    fn accounts(&self) -> Vec<String> {
        self.secrets().into_keys().collect()
    }
}

fn account(id: &str, kind: SecretKind) -> String {
    let kind = match kind {
        SecretKind::Password => "password",
        SecretKind::Passphrase => "passphrase",
        SecretKind::RootPassword => "root_password",
        SecretKind::OneKeyPassword => "onekey_password",
    };
    format!("{id}:{kind}")
}

/// The account that holds the passphrase of the private key at `path`.
fn key_account(path: &str) -> String {
    let (id, kind) = passphrase_slot(path);
    account(&id, kind)
}

impl SshSecretStore for Service {
    fn set(&self, id: &str, kind: SecretKind, secret: &str) -> Result<(), SshSecretStoreError> {
        self.put(&account(id, kind), secret);
        Ok(())
    }

    fn get(
        &self,
        id: &str,
        kind: SecretKind,
    ) -> Result<Option<Zeroizing<String>>, SshSecretStoreError> {
        let secret = self.0.lock().unwrap().get(&account(id, kind)).cloned();
        Ok(secret.map(Zeroizing::new))
    }

    fn delete(&self, id: &str, kind: SecretKind) -> Result<(), SshSecretStoreError> {
        self.0.lock().unwrap().remove(&account(id, kind));
        Ok(())
    }
}

/// The keychain, in the application's place.
#[derive(Default)]
struct Keychain {
    /// The secrets Zap saved for SSH hosts.
    zap: Service,
    /// ZapNG's own.
    own: Service,
    locked: AtomicBool,
    /// How often passphrases were to be deleted.
    deletions: AtomicUsize,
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
        let secret = self.zap.secrets().remove(key);
        if let Some(secret) = &secret {
            self.own.put(key, secret);
        }
        Ok(secret.is_some())
    }

    fn copy_ssh_passphrase(&self, service: &str, id: &str, key: &str) -> Result<bool, String> {
        assert_eq!(service, "zap.ssh");
        import_passphrase(&self.own, key, || self.zap.get(id, SecretKind::Passphrase))
            .map_err(|error| error.to_string())
    }

    fn delete_ssh_passphrases(&self, ids: &[String]) -> Result<(), String> {
        self.deletions.fetch_add(1, Ordering::SeqCst);
        if self.locked.load(Ordering::SeqCst) {
            return Err(SshSecretStoreError::WouldAsk.to_string());
        }
        for (id, kind) in old_passphrase_slots(ids.iter().map(String::as_str)) {
            self.own.delete(&id, kind).unwrap();
        }
        Ok(())
    }
}

/// A home directory with an install in it.
struct Install {
    home: tempfile::TempDir,
    plugin: Plugin,
    placed: BTreeMap<String, Option<PathBuf>>,
    keychain: Arc<Keychain>,
    /// The host of every call, which compiles the plugin once. `None` makes one for each call,
    /// as each process of ZapNG has its own.
    host: Option<PluginHost>,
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
            host: None,
            calls: AtomicUsize::new(0),
        };
        install.create_directories();
        Some(install)
    }

    fn create_directories(&self) {
        std::fs::create_dir_all(self.config()).unwrap();
        std::fs::create_dir_all(self.state()).unwrap();
    }

    /// Makes it an install in which an earlier version left nothing again.
    fn clear(&self) {
        for entry in std::fs::read_dir(self.home.path()).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() != "bundled" {
                std::fs::remove_dir_all(entry.path()).unwrap();
            }
        }
        self.create_directories();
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
        self.start_with(is_new_install, &Run::default())
    }

    fn start_with(&self, is_new_install: bool, run: &Run) -> Vec<MigrationFailure> {
        Migrations::new(&self.plugin, &self.work()).run(
            || is_new_install,
            &Database::at(self.database()),
            run,
            |payload| {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.call_with(MIGRATE_HOOK, payload, run)
            },
        )
    }

    fn call(&self, hook: &str, payload: &str) -> anyhow::Result<String> {
        self.call_with(hook, payload, &Run::default())
    }

    fn call_with(&self, hook: &str, payload: &str, run: &Run) -> anyhow::Result<String> {
        let new_host;
        let host = match &self.host {
            Some(host) => host,
            None => {
                new_host = self.new_host()?;
                &new_host
            }
        };
        host.call(&self.plugin, hook, payload, "", run)
    }

    fn new_host(&self) -> anyhow::Result<PluginHost> {
        PluginHost::new(
            HostDirs {
                home: self.home.path().to_owned(),
                work: self.work(),
                placed: self.placed.clone(),
                config_files: self.config_files(),
            },
            self.keychain.clone(),
        )
    }

    /// The configuration files, in the directory that stands for the usual one.
    fn config_files(&self) -> ConfigPaths {
        let mut files = support::config_files(self.home.path());
        if let Some(Some(placed)) = self.placed.get(".config/zap-ng") {
            files.settings = placed.join("settings.toml");
            files.zap_ng = placed.join("zap-ng.toml");
            files.ssh_profiles = placed.join("ssh-profiles.toml");
            files.ssh_manager = placed.join("ssh/manager.toml");
        }
        files
    }

    /// The user's repository, which no directory the plugin is given reaches.
    fn dotfiles(&self) -> PathBuf {
        let dotfiles = self.home.path().join("dotfiles");
        std::fs::create_dir_all(&dotfiles).unwrap();
        dotfiles
    }

    /// An install whose `settings.toml` is a link into the repository, where it holds a
    /// profile's lists.
    fn with_linked_settings() -> Option<Self> {
        let install = Self::new()?;
        let file = install.dotfiles().join("mine.toml");
        std::fs::write(&file, ONE_PROFILE).unwrap();
        symlink(file, install.settings()).unwrap();
        Some(install)
    }

    /// Starts and returns why the command lists were not converted.
    fn start_failing(&self) -> String {
        let mut failures = self.start(false);
        assert_eq!(failures.len(), 1, "{failures:?}");
        let failure = failures.remove(0);
        assert_eq!(
            (failure.step, failure.part.as_str()),
            (4, "command-permissions")
        );
        let home = self.home.path().to_string_lossy().into_owned();
        assert!(!failure.error.contains(&home), "{}", failure.error);
        failure.error
    }

    fn settings(&self) -> PathBuf {
        self.config().join("settings.toml")
    }

    fn zap_ng(&self) -> PathBuf {
        self.config().join("zap-ng.toml")
    }

    /// The list `key` that holds for every profile; `None` where the file has none.
    fn list(&self, key: &str) -> Option<Vec<String>> {
        let text = std::fs::read_to_string(self.zap_ng()).unwrap_or_default();
        let settings: toml::Table = toml::from_str(&text).unwrap();
        let list = settings.get("agent")?.get(key)?.clone();
        Some(list.try_into().unwrap())
    }

    /// The names in the configuration directory.
    fn configuration(&self) -> Vec<String> {
        names(&self.config())
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

/// The names in `directory`.
fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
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
    assert_eq!(install.record(), "5");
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
    assert_eq!((install.record().as_str(), install.calls()), ("5", 0));

    run_migrations_again(&install.work(), "import-zap", &Run::default()).unwrap();
    std::fs::write(install.single_file(), PROFILES).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(
        by_id(load_profiles(&install.ssh()).unwrap()),
        read_single_file(PROFILES)
    );
    assert_eq!((install.record().as_str(), install.calls()), ("5", 1));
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
    assert_eq!(install.record(), "5");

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
    // An update copies nothing in the keychain.
    assert!(install.keychain.own.secrets().is_empty());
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
        [
            (2, "ssh"),
            (3, "left-panel"),
            (4, "command-permissions"),
            (5, "ssh-passphrases")
        ]
    );
    assert!(failures[0].error.starts_with("the database can't be read"));
    // What needs no database was done.
    assert_eq!(load_profiles(&install.ssh()).unwrap().profiles.len(), 10);
    assert_eq!(install.record(), "1");

    std::fs::remove_file(install.database()).unwrap();
    execute(&install.database(), LATEST_TABLES);
    assert_eq!(install.start(false), []);
    assert_eq!(load_profiles(&install.ssh()).unwrap().profiles.len(), 13);
    assert_eq!(install.record(), "5");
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
        zap: Service::with(&[
            "s1:password",
            "s2:passphrase",
            "c1:passphrase",
            "s9:password",
        ]),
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
    run_migrations_again(&install.work(), "import-zap", &Run::default()).unwrap();
    let report = install.call("import", r#"{"settings_routes":[]}"#).unwrap();
    assert!(report.contains(r#""errors":[]"#), "{report}");

    assert_eq!(install.start(false), []);
    let document = load_profiles(&install.ssh()).unwrap();
    assert!(document.profile("s9").is_some());
    assert!(document.profile("s2").is_none());
    assert_eq!(
        install.keychain.own.accounts(),
        [
            key_account("/keys/ops"),
            "s1:password".to_owned(),
            "s9:password".to_owned()
        ]
    );
    assert_eq!(
        select(
            &install.database(),
            "SELECT left_panel AS text FROM panels WHERE left_panel IS NOT NULL ORDER BY tab_id"
        ),
        [panel("WarpDrive"), panel("FileTree")]
    );

    // Zap's settings alone, imported again, bring no hosts: the keychain is not asked.
    install.keychain.own.0.lock().unwrap().clear();
    run_migrations_again(&install.work(), "import-zap", &Run::default()).unwrap();
    install
        .call("import", r#"{"settings_routes":[],"only_settings":true}"#)
        .unwrap();
    assert_eq!(install.start(false), []);
    assert!(install.keychain.own.secrets().is_empty());
}

/// What a connection to the profile `id` answers by itself when ssh asks for the passphrase of
/// the private key at `path`; `None` when the user is asked.
fn answered(install: &Install, id: &str, path: &str) -> Option<String> {
    let document = load_profiles(&install.ssh()).unwrap();
    let profile = document.resolve(document.profile(id).unwrap());
    let mut questions = Questions::new(install.keychain.own.clone());
    questions.register("t", Launch::new(&document, &profile, "me"));
    match questions.receive(&AskpassRequest {
        token: "t".to_owned(),
        kind: String::new(),
        prompt: format!("Enter passphrase for key '{path}': "),
    }) {
        Outcome::Reply(AskpassReply::Answer(answer)) => Some(answer),
        _ => None,
    }
}

#[test]
fn a_host_imported_with_its_passphrase_connects_without_a_question() {
    let Some(mut install) = Install::new() else {
        return;
    };
    install.keychain = Arc::new(Keychain {
        zap: Service::with(&[
            "s2:passphrase",
            "a:passphrase",
            "b:passphrase",
            "c1:passphrase",
        ]),
        ..Default::default()
    });
    // Its passphrase was typed in ZapNG before the import.
    install.keychain.own.put(&key_account("/keys/ops"), "typed");
    let zap = install.home.path().join(".local/state/zap");
    std::fs::create_dir_all(&zap).unwrap();
    execute(
        &zap.join("warp.sqlite"),
        &format!(
            "{LATEST_TABLES}
            INSERT INTO ssh_nodes (id, kind, name, sort_order) VALUES
              ('b', 'server', 'b', 6), ('a', 'server', 'a', 5);
            INSERT INTO ssh_servers (node_id, host, auth_type, key_path) VALUES
              ('a', 'a.lan', 'key', '~/.ssh/shared'), ('b', 'b.lan', 'key', '~/.ssh/shared');"
        ),
    );
    run_migrations_again(&install.work(), "import-zap", &Run::default()).unwrap();
    install.call("import", r#"{"settings_routes":[]}"#).unwrap();
    let zaps = install.keychain.zap.secrets();
    assert_eq!(install.start(false), []);

    let answer = |id: &str, path: &str| answered(&install, id, path);
    assert_eq!(
        answer("s2", "/keys/id").as_deref(),
        Some("secret of s2:passphrase")
    );
    // Of two hosts with one key, the first in Zap's list gives the passphrase to both.
    let shared = dirs::home_dir().unwrap().join(".ssh/shared");
    for id in ["a", "b"] {
        assert_eq!(
            answer(id, &shared.to_string_lossy()).as_deref(),
            Some("secret of a:passphrase")
        );
    }
    // What was there stays.
    assert_eq!(answer("s3", "/keys/ops").as_deref(), Some("typed"));
    // Nothing is under an id, and Zap has all it had.
    assert_eq!(install.keychain.own.secrets().len(), 3);
    assert!(
        install
            .keychain
            .own
            .accounts()
            .iter()
            .all(|account| account.starts_with("key:"))
    );
    assert_eq!(install.keychain.zap.secrets(), zaps);
}

/// An install whose earlier version saved passphrases under the ids of its hosts, in a keychain
/// in which Zap has secrets under the same ids.
fn install_with_old_passphrases() -> Option<Install> {
    let mut install = Install::with_database(LATEST_TABLES)?;
    let zap = Service::with(&["s2:passphrase", "c1:passphrase"]);
    let own = Service::with(&[
        "s1:password",
        "s1:passphrase",
        "s2:passphrase",
        "s2:root_password",
        "c1:passphrase",
        "c1:onekey_password",
        "somebody:passphrase",
        &key_account("/keys/id"),
    ]);
    install.keychain = Arc::new(Keychain {
        zap,
        own,
        ..Default::default()
    });
    Some(install)
}

#[test]
fn passphrases_saved_under_ids_are_deleted_once_and_nothing_else_is() {
    let Some(install) = install_with_old_passphrases() else {
        return;
    };
    let keychain = &install.keychain;
    let (zaps, mut left) = (keychain.zap.secrets(), keychain.own.secrets());
    left.retain(|account, _| {
        !["s1:passphrase", "s2:passphrase", "c1:passphrase"].contains(&account.as_str())
    });
    assert_eq!(left.len(), 5);

    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "5");
    assert_eq!(keychain.own.secrets(), left);
    assert_eq!(keychain.zap.secrets(), zaps);

    assert_eq!(install.start(false), []);
    assert_eq!(keychain.deletions.load(Ordering::SeqCst), 1);
}

#[test]
fn a_locked_keychain_leaves_the_old_passphrases_to_the_next_start() {
    let Some(install) = install_with_old_passphrases() else {
        return;
    };
    let keychain = &install.keychain;
    let before = keychain.own.secrets();
    keychain.locked.store(true, Ordering::SeqCst);
    let failures = install.start(false);
    assert_eq!(failures.len(), 1);
    // The profiles themselves were converted.
    assert_eq!(
        (failures[0].step, failures[0].part.as_str()),
        (5, "ssh-passphrases")
    );
    assert_eq!(load_profiles(&install.ssh()).unwrap().profiles.len(), 3);
    assert_eq!(install.record(), "4");
    assert_eq!(keychain.own.secrets(), before);

    keychain.locked.store(false, Ordering::SeqCst);
    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "5");
    assert_eq!(keychain.own.secrets().len(), before.len() - 3);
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

/// Statements that store a profile of this name with these entries in its two lists.
fn stored_profile(name: &str, allow: &[&str], ask: &[&str]) -> String {
    let entries = |list: &[&str]| -> String {
        let entries: Vec<String> = list
            .iter()
            .map(|entry| format!(r#"{{"AnchoredRegex":"^{entry}$"}}"#))
            .collect();
        entries.join(",")
    };
    let is_default = name == "Default";
    format!(
        r#"INSERT INTO generic_string_objects (data) VALUES (
            '{{"name":"{name}","is_default_profile":{is_default},"command_denylist":[{}],"command_allowlist":[{}],"web_search_enabled":true}}');
        INSERT INTO object_metadata (object_type, client_id, shareable_object_id) VALUES (
            'GENERIC_STRING_JSON_AIEXECUTIONPROFILE', '{name}', last_insert_rowid());"#,
        entries(ask),
        entries(allow),
    )
}

/// The profiles in the database that still have a list.
fn stored_lists(database: &Path) -> Vec<String> {
    select(
        database,
        "SELECT data AS text FROM generic_string_objects WHERE data LIKE '%command_%list%'",
    )
}

fn texts(entries: &[&str]) -> Option<Vec<String>> {
    Some(entries.iter().map(ToString::to_string).collect())
}

/// What an earlier version wrote for one profile.
const ONE_PROFILE: &str = r#"# mine
[agents.execution_profiles.default]
name = "Default"
command_denylist = ["git push.*"]
command_allowlist = ["git status", "make .*"]
web_search_enabled = true # yes
"#;

#[test]
fn the_command_lists_of_one_profile_in_the_file_hold_for_all() {
    let Some(install) = Install::new() else {
        return;
    };
    std::fs::write(install.settings(), ONE_PROFILE).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "5");
    assert_eq!(
        install.list("command_allow_list"),
        texts(&["git status", "make .*"])
    );
    assert_eq!(install.list("command_ask_list"), texts(&["git push.*"]));
    assert_eq!(
        std::fs::read_to_string(install.settings()).unwrap(),
        "# mine\n[agents.execution_profiles.default]\nname = \"Default\"\n\
         web_search_enabled = true # yes\n"
    );

    // What the user removes since stays away, on the next start and when all steps run again.
    std::fs::write(
        install.zap_ng(),
        "[agent]\ncommand_allow_list = []\ncommand_ask_list = []\n",
    )
    .unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(install.calls(), 1);
    run_migrations_again(&install.work(), "import-zap", &Run::default()).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(install.calls(), 2);
    assert_eq!(install.list("command_allow_list"), texts(&[]));
    assert_eq!(install.list("command_ask_list"), texts(&[]));
}

/// An entry on one profile's allow list and another's ask list is on both, and the ask list goes
/// before the allow list.
#[test]
fn the_command_lists_of_several_profiles_become_one() {
    let Some(install) = Install::new() else {
        return;
    };
    let second = "[agents.execution_profiles.profile-1]\n\
        command_denylist = [\"make .*\", \"git push.*\"]\ncommand_allowlist = [\"ls\"]\n";
    std::fs::write(install.settings(), format!("{ONE_PROFILE}\n{second}")).unwrap();
    std::fs::write(
        install.zap_ng(),
        "[agent]\ncommand_blacklist = [\"mkfs.*\"]\n",
    )
    .unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(
        install.list("command_allow_list"),
        texts(&["git status", "make .*", "ls"])
    );
    assert_eq!(
        install.list("command_ask_list"),
        texts(&["git push.*", "make .*"])
    );
    assert_eq!(install.list("command_deny_list"), texts(&["mkfs.*"]));
    assert_eq!(install.list("command_blacklist"), None);
    assert_eq!(install.configuration(), ["settings.toml", "zap-ng.toml"]);
}

#[test]
fn command_lists_left_out_or_at_their_default_stay_at_it() {
    let Some(install) = Install::new() else {
        return;
    };
    let built_in = [
        "bash", "fish", "pwsh", "sh", "zsh", "curl", "eval", "exec", "source", "wget", "dig",
        "nslookup", "host", "ssh", "scp", "rsync", "telnet", "rm",
    ]
    .map(|command| format!(r"{command}(\s.*)?"));
    std::fs::write(
        install.settings(),
        format!(
            "[agents.execution_profiles.default]\nname = \"Default\"\n\n\
             [agents.execution_profiles.b]\ncommand_denylist = {built_in:?}\n\
             command_allowlist = []\n"
        ),
    )
    .unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(install.configuration(), ["settings.toml"]);
    assert_eq!(
        std::fs::read_to_string(install.settings()).unwrap(),
        "[agents.execution_profiles.default]\nname = \"Default\"\n\n\
         [agents.execution_profiles.b]\n"
    );
}

#[test]
fn the_command_lists_of_profiles_in_the_database_hold_for_all() {
    let Some(install) = Install::with_database(&format!(
        "{OBJECT_TABLES} {} {}
        INSERT INTO generic_string_objects (data) VALUES ('{{\"command_allowlist\":1}}');
        INSERT INTO object_metadata (object_type, shareable_object_id) VALUES (
            'GENERIC_STRING_JSON_PREFERENCE', last_insert_rowid());",
        stored_profile("Default", &["git status"], &["git push.*"]),
        stored_profile("Second", &["ls"], &["rm .*"]),
    )) else {
        return;
    };
    assert_eq!(install.start(false), []);
    assert_eq!(
        install.list("command_allow_list"),
        texts(&["git status", "ls"])
    );
    assert_eq!(
        install.list("command_ask_list"),
        texts(&["git push.*", "rm .*"])
    );
    // The profiles are there for ZapNG to move, with everything but the lists.
    assert_eq!(
        stored_lists(&install.database()),
        [r#"{"command_allowlist":1}"#]
    );
    assert_eq!(
        select(
            &install.database(),
            "SELECT group_concat(json_extract(data, '$.name') || json_extract(data, \
             '$.web_search_enabled')) AS text FROM generic_string_objects WHERE id < 3"
        ),
        ["Default1,Second1"]
    );
}

#[test]
fn the_command_lists_in_the_file_go_before_those_left_in_the_database() {
    let Some(install) = Install::with_database(&format!(
        "{OBJECT_TABLES} {}",
        stored_profile("Default", &["removed since"], &["rm .*"])
    )) else {
        return;
    };
    std::fs::write(install.settings(), ONE_PROFILE).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(
        install.list("command_allow_list"),
        texts(&["git status", "make .*"])
    );
    assert_eq!(install.list("command_ask_list"), texts(&["git push.*"]));
    assert!(stored_lists(&install.database()).is_empty());
}

#[test]
fn command_lists_in_a_file_that_cannot_be_read_wait_for_its_repair() {
    let broken = ONE_PROFILE.replace("name = \"Default\"", "name = \"Default");
    let Some(install) = Install::with_database(&format!(
        "{OBJECT_TABLES} {}",
        stored_profile("Default", &["removed since"], &["rm .*"])
    )) else {
        return;
    };
    std::fs::write(install.settings(), &broken).unwrap();
    let failures = install.start(false);
    assert_eq!(failures.len(), 1);
    assert_eq!(
        (failures[0].step, failures[0].part.as_str()),
        (4, "command-permissions")
    );
    assert!(
        failures[0].error.starts_with("settings.toml, line 3: "),
        "{}",
        failures[0].error
    );
    assert_eq!(install.record(), "3");
    assert_eq!(std::fs::read_to_string(install.settings()).unwrap(), broken);
    assert_eq!(install.configuration(), ["settings.toml"]);
    assert_eq!(stored_lists(&install.database()).len(), 1);

    std::fs::write(install.settings(), ONE_PROFILE).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "5");
    assert_eq!(
        install.list("command_allow_list"),
        texts(&["git status", "make .*"])
    );
}

#[test]
fn an_import_brings_the_command_lists_of_zaps_profiles_once() {
    let Some(install) = Install::new() else {
        return;
    };
    // The user has lists of their own in ZapNG already.
    std::fs::write(
        install.zap_ng(),
        "[agent]\ncommand_allow_list = [\"cargo test\"]\n",
    )
    .unwrap();
    assert_eq!(install.start(false), []);

    let zap = install.home.path().join(".local/state/zap");
    let zap_config = install.home.path().join(".config/zap");
    std::fs::create_dir_all(&zap).unwrap();
    std::fs::create_dir_all(&zap_config).unwrap();
    std::fs::write(
        zap_config.join("settings.toml"),
        "[agents.profiles]\nagent_mode_command_execution_allowlist = [\"replaced\"]\n",
    )
    .unwrap();
    execute(
        &zap.join("warp.sqlite"),
        &format!(
            "PRAGMA journal_mode = WAL; {OBJECT_TABLES} {}",
            stored_profile("Default", &["git status"], &["git push.*"])
        ),
    );
    run_migrations_again(&install.work(), "import-zap", &Run::default()).unwrap();
    let report = install.call("import", r#"{"settings_routes":[]}"#).unwrap();
    assert!(report.contains(r#""errors":[]"#), "{report}");
    assert_eq!(install.start(false), []);
    assert_eq!(
        install.list("command_allow_list"),
        texts(&["cargo test", "git status"])
    );
    assert_eq!(install.list("command_ask_list"), texts(&["git push.*"]));

    // Zap's settings alone, imported again, do not bring back what the user removed.
    let mine = "[agent]\ncommand_ask_list = []\n";
    std::fs::write(install.zap_ng(), mine).unwrap();
    run_migrations_again(&install.work(), "import-zap", &Run::default()).unwrap();
    install
        .call("import", r#"{"settings_routes":[],"only_settings":true}"#)
        .unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(std::fs::read_to_string(install.zap_ng()).unwrap(), mine);
}

/// What is left of [`ONE_PROFILE`] once its lists are taken.
const ONE_PROFILE_WITHOUT_LISTS: &str = "# mine\n[agents.execution_profiles.default]\n\
    name = \"Default\"\nweb_search_enabled = true # yes\n";

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_linked_settings_file_is_converted_where_it_is() {
    let Some(install) = Install::with_linked_settings() else {
        return;
    };
    // The other steps go the way they go for everybody.
    std::fs::write(install.single_file(), PROFILES).unwrap();
    let file = install.dotfiles().join("mine.toml");
    set_mode(&file, 0o644);
    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "5");
    assert!(install.settings().is_symlink());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        ONE_PROFILE_WITHOUT_LISTS
    );
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert_eq!(names(&install.dotfiles()), ["mine.toml"]);
    assert_eq!(
        install.list("command_allow_list"),
        texts(&["git status", "make .*"])
    );
    assert_eq!(
        by_id(load_profiles(&install.ssh()).unwrap()),
        read_single_file(PROFILES)
    );
    assert_eq!(install.start(false), []);
    assert_eq!(install.calls(), 1);
}

#[test]
fn both_files_linked_through_other_links_are_converted() {
    let Some(install) = Install::new() else {
        return;
    };
    let dotfiles = install.dotfiles();
    std::fs::create_dir(dotfiles.join("zap-ng")).unwrap();
    std::fs::write(dotfiles.join("zap-ng/settings.toml"), ONE_PROFILE).unwrap();
    std::fs::write(
        dotfiles.join("zap-ng/zap-ng.toml"),
        "# lists\n[agent]\ncommand_blacklist = [\"mkfs.*\"]\n",
    )
    .unwrap();
    // A relative link, to a link, through a linked directory.
    symlink("dotfiles/zap-ng", install.home.path().join("current")).unwrap();
    symlink("../current/settings.toml", dotfiles.join("chained.toml")).unwrap();
    symlink("../../dotfiles/chained.toml", install.settings()).unwrap();
    symlink("../../current/zap-ng.toml", install.zap_ng()).unwrap();

    assert_eq!(install.start(false), []);
    assert!(install.settings().is_symlink() && install.zap_ng().is_symlink());
    assert!(dotfiles.join("chained.toml").is_symlink());
    assert_eq!(install.list("command_deny_list"), texts(&["mkfs.*"]));
    assert_eq!(install.list("command_ask_list"), texts(&["git push.*"]));
    assert_eq!(
        std::fs::read_to_string(dotfiles.join("zap-ng/settings.toml")).unwrap(),
        ONE_PROFILE_WITHOUT_LISTS
    );
    assert_eq!(
        names(&dotfiles.join("zap-ng")),
        ["settings.toml", "zap-ng.toml"]
    );
    assert_eq!(install.configuration(), ["settings.toml", "zap-ng.toml"]);
}

#[test]
fn a_linked_configuration_directory_is_converted_where_it_is() {
    let Some(install) = Install::new() else {
        return;
    };
    let directory = install.dotfiles().join("zap-ng");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("settings.toml"), ONE_PROFILE).unwrap();
    std::fs::write(directory.join("ssh-profiles.toml"), PROFILES).unwrap();
    std::fs::remove_dir(install.config()).unwrap();
    symlink(&directory, install.config()).unwrap();
    assert_eq!(install.start(false), []);
    assert!(install.config().is_symlink());
    assert_eq!(
        names(&directory),
        [
            "settings.toml",
            "ssh",
            "ssh-profiles.toml.bak",
            "zap-ng.toml"
        ]
    );
    assert_eq!(install.list("command_ask_list"), texts(&["git push.*"]));
}

#[test]
fn a_link_that_leads_to_no_file_is_told_and_tried_again() {
    let Some(install) = Install::new() else {
        return;
    };
    let file = install.dotfiles().join("mine.toml");
    symlink(&file, install.settings()).unwrap();
    assert_eq!(
        install.start_failing(),
        "settings.toml is a link to a file that does not exist"
    );
    assert_eq!(install.record(), "3");
    assert!(install.settings().is_symlink() && !file.exists());

    std::fs::create_dir(&file).unwrap();
    assert_eq!(install.start_failing(), "settings.toml is not a file");
    std::fs::remove_dir(&file).unwrap();

    symlink(install.settings(), &file).unwrap();
    let error = install.start_failing();
    assert!(error.contains("symbolic links"), "{error}");
    std::fs::remove_file(&file).unwrap();

    std::fs::write(&file, ONE_PROFILE).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "5");
    assert_eq!(install.list("command_ask_list"), texts(&["git push.*"]));
}

#[test]
fn a_linked_file_that_cannot_be_written_leaves_both_as_they_were() {
    let Some(install) = Install::with_linked_settings() else {
        return;
    };
    let file = install.dotfiles().join("mine.toml");
    set_mode(&file, 0o444);
    if std::fs::File::options().write(true).open(&file).is_ok() {
        // As root.
        return;
    }
    let error = install.start_failing();
    assert!(
        error.starts_with("settings.toml can't be written: "),
        "{error}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), ONE_PROFILE);
    assert_eq!(install.configuration(), ["settings.toml"]);
    assert_eq!(names(&install.dotfiles()), ["mine.toml"]);

    // Without the lists in it there is nothing left to write.
    set_mode(&file, 0o644);
    std::fs::write(&file, ONE_PROFILE_WITHOUT_LISTS).unwrap();
    set_mode(&file, 0o444);
    assert_eq!(install.start(false), []);
}

#[test]
fn a_linked_file_in_a_directory_that_cannot_be_written_is_converted() {
    let Some(install) = Install::with_linked_settings() else {
        return;
    };
    set_mode(&install.dotfiles(), 0o555);
    let failures = install.start(false);
    set_mode(&install.dotfiles(), 0o755);
    assert_eq!(failures, []);
    assert_eq!(
        std::fs::read_to_string(install.settings()).unwrap(),
        ONE_PROFILE_WITHOUT_LISTS
    );
    assert_eq!(names(&install.dotfiles()), ["mine.toml"]);
}

#[test]
fn a_run_stopped_at_a_linked_file_is_completed_and_leaves_nothing_beside_it() {
    let Some(install) = Install::with_linked_settings() else {
        return;
    };
    // The new lists were in place, and the linked file only written under another name.
    std::fs::write(
        install.zap_ng(),
        "[agent]\ncommand_allow_list = [\"git status\", \"make .*\"]\n\
         command_ask_list = [\"git push.*\"]\n",
    )
    .unwrap();
    let left = install.dotfiles().join(".mine.toml.zap-ng-unfinished");
    std::fs::write(&left, "# mi").unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(names(&install.dotfiles()), ["mine.toml"]);
    assert_eq!(
        std::fs::read_to_string(install.settings()).unwrap(),
        ONE_PROFILE_WITHOUT_LISTS
    );
    assert_eq!(
        install.list("command_allow_list"),
        texts(&["git status", "make .*"])
    );

    // Also where nothing is left to convert.
    std::fs::write(&left, "# mi").unwrap();
    run_migrations_again(&install.work(), "import-zap", &Run::default()).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(names(&install.dotfiles()), ["mine.toml"]);
}

/// Migrations that take too much memory leave the old files, and say why.
#[test]
fn migrations_over_the_memory_limit_leave_the_old_files() {
    let Some(install) = Install::with_profiles(PROFILES) else {
        return;
    };
    std::fs::write(install.settings(), ONE_PROFILE).unwrap();
    let run = Run::default();
    run.limit_memory(Some(1 << 20));
    let failures = install.start_with(false, &run);
    assert_eq!(failures.len(), 5);
    assert!(
        failures
            .iter()
            .all(|failure| failure.cause == FailureCause::OverMemoryLimit),
        "{failures:?}"
    );
    assert_eq!(install.record(), "0");
    let single_file = std::fs::read_to_string(install.single_file()).unwrap();
    assert_eq!(single_file, PROFILES);
    let settings = std::fs::read_to_string(install.settings()).unwrap();
    assert_eq!(settings, ONE_PROFILE);

    // Without the limit the next start converts them.
    let run = Run::default();
    assert_eq!(install.start_with(false, &run), []);
    assert!(!install.single_file().exists());
    eprintln!("the migrations took {} bytes of memory", run.peak_memory());
}

/// Whatever the plugin is doing when it is stopped, each configuration file is the old one or
/// the new one, and the next start completes the conversion.
#[test]
fn migrations_stopped_anywhere_leave_whole_files_and_are_completed() {
    let Some(mut install) = Install::new() else {
        return;
    };
    // Nearly all the time of a call goes into compiling the plugin.
    install.host = Some(install.new_host().unwrap());
    let leave_old_files = || {
        install.clear();
        std::fs::write(install.single_file(), PROFILES).unwrap();
        std::fs::write(install.settings(), ONE_PROFILE).unwrap();
    };
    leave_old_files();
    assert_eq!(install.start(false), []);
    let new_profiles = by_id(load_profiles(&install.ssh()).unwrap());
    let new_settings = std::fs::read_to_string(install.settings()).unwrap();
    let new_zap_ng = std::fs::read_to_string(install.zap_ng()).unwrap();
    assert_ne!(new_settings, ONE_PROFILE);

    let mut stopped = 0;
    let mut converted_profiles = 0;
    // Every sign takes too long; an odd distance meets every kind of them.
    for sign in (1..).step_by(7) {
        leave_old_files();
        let run = Run::default();
        run.stop_at_sign(sign);
        let failures = install.start_with(false, &run);
        if !run.is_stop_requested() {
            assert_eq!(failures, []);
            break;
        }
        // None failed where they were done before the stop took effect.
        if !failures.is_empty() {
            stopped += 1;
            assert_eq!(failures.len(), 5);
            assert!(
                failures
                    .iter()
                    .all(|failure| failure.cause == FailureCause::Stopped),
                "{failures:?}"
            );
            assert_eq!(install.record(), "0");
        }

        if install.single_file().exists() {
            let text = std::fs::read_to_string(install.single_file()).unwrap();
            assert_eq!(text, PROFILES, "stopped at sign {sign}");
            assert!(!install.ssh().join("profiles").exists());
        } else {
            let profiles = by_id(load_profiles(&install.ssh()).unwrap());
            assert_eq!(profiles, new_profiles, "stopped at sign {sign}");
            converted_profiles += 1;
        }
        let settings = std::fs::read_to_string(install.settings()).unwrap();
        assert!([ONE_PROFILE, &new_settings].contains(&settings.as_str()));
        let zap_ng = std::fs::read_to_string(install.zap_ng()).unwrap_or_default();
        assert!(["", &new_zap_ng].contains(&zap_ng.as_str()));

        assert_eq!(install.start(false), []);
        assert_eq!(by_id(load_profiles(&install.ssh()).unwrap()), new_profiles);
        assert_eq!(
            std::fs::read_to_string(install.settings()).unwrap(),
            new_settings
        );
        assert_eq!(
            std::fs::read_to_string(install.zap_ng()).unwrap(),
            new_zap_ng
        );
    }
    eprintln!("stopped at {stopped} signs, {converted_profiles} after the profiles");
    assert!(stopped > 10 && converted_profiles > 0);
}

#[test]
fn an_import_reads_and_replaces_linked_settings() {
    let Some(install) = Install::with_linked_settings() else {
        return;
    };
    let dotfiles = install.dotfiles();
    let zap = "[network]\nproxy_url = \"http://proxy\"\n\n[appearance]\ntheme = \"Dark\"\n";
    std::fs::write(dotfiles.join("zap.toml"), zap).unwrap();
    std::fs::write(dotfiles.join("zap-ng.toml"), "# mine\n").unwrap();
    symlink(dotfiles.join("zap-ng.toml"), install.zap_ng()).unwrap();
    let zap_config = install.home.path().join(".config/zap");
    std::fs::create_dir_all(&zap_config).unwrap();
    symlink(dotfiles.join("zap.toml"), zap_config.join("settings.toml")).unwrap();

    let modified = install.call("settings-modified", "").unwrap();
    assert!(modified.parse::<u64>().unwrap() > 0);
    let report = install
        .call(
            "import",
            r#"{"settings_routes":[["network.proxy_url","network.proxy.url"]]}"#,
        )
        .unwrap();
    assert_eq!(
        report,
        r#"{"files":1,"settings_moved":1,"settings_renamed":0,"secrets":0,"errors":[]}"#
    );
    let read = |name: &str| std::fs::read_to_string(dotfiles.join(name)).unwrap();
    assert_eq!(read("mine.toml"), "[appearance]\ntheme = \"Dark\"\n");
    assert!(read("zap-ng.toml").contains("url = \"http://proxy\""));
    assert_eq!(read("zap.toml"), zap);
    assert!(install.settings().is_symlink() && install.zap_ng().is_symlink());
    assert_eq!(names(&dotfiles), ["mine.toml", "zap-ng.toml", "zap.toml"]);
}

#[test]
fn a_linked_profiles_file_is_converted_and_stays_in_the_repository() {
    let Some(install) = Install::with_database(LATEST_TABLES) else {
        return;
    };
    let dotfiles = install.dotfiles();
    let file = dotfiles.join("profiles.toml");
    symlink("../../dotfiles/linked.toml", install.single_file()).unwrap();
    symlink("profiles.toml", dotfiles.join("linked.toml")).unwrap();

    // The hosts of the database do not go first, or the file would be taken for converted.
    let failures = install.start(false);
    let told: Vec<(u32, &str)> = failures
        .iter()
        .map(|failure| (failure.step, failure.error.as_str()))
        .collect();
    assert_eq!(
        told,
        [
            (
                1,
                "ssh-profiles.toml is a link to a file that does not exist"
            ),
            (2, "ssh-profiles.toml has to be converted first"),
        ]
    );
    assert!(!install.ssh().exists() && install.single_file().is_symlink());

    std::fs::write(&file, PROFILES).unwrap();
    // It is only read.
    set_mode(&file, 0o444);
    set_mode(&dotfiles, 0o555);
    let failures = install.start(false);
    set_mode(&dotfiles, 0o755);
    assert_eq!(failures, []);
    assert_eq!(install.record(), "5");

    let before = read_single_file(PROFILES);
    let after = load_profiles(&install.ssh()).unwrap();
    for profile in &before.profiles {
        assert_eq!(after.profile(&profile.id), Some(profile));
    }
    assert_eq!(after.profiles.len(), before.profiles.len() + 3);
    // As everybody's file it has another name now: the link, not what it leads to.
    assert!(!install.single_file().is_symlink() && install.backup().is_symlink());
    assert_eq!(std::fs::read_to_string(install.backup()).unwrap(), PROFILES);
    assert_eq!(names(&dotfiles), ["linked.toml", "profiles.toml"]);
}

#[test]
fn hosts_are_added_to_a_linked_manager_file() {
    let Some(install) = Install::with_database(LATEST_TABLES) else {
        return;
    };
    let file = install.dotfiles().join("ssh.toml");
    let mine = "# mine\n[options]\nshow_recent_profiles = 9\n";
    std::fs::create_dir(install.ssh()).unwrap();
    let link = install.ssh().join("manager.toml");
    symlink(&file, &link).unwrap();
    let failures = install.start(false);
    let told: Vec<(u32, &str)> = failures
        .iter()
        .map(|failure| (failure.step, failure.error.as_str()))
        .collect();
    let missing = "manager.toml is a link to a file that does not exist";
    assert_eq!(told, [(2, missing), (5, missing)]);
    std::fs::write(&file, mine).unwrap();
    set_mode(&file, 0o444);
    if std::fs::File::options().write(true).open(&file).is_err() {
        let failures = install.start(false);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert_eq!(failures[0].step, 2);
        assert!(
            failures[0]
                .error
                .starts_with("ssh: manager.toml can't be written: "),
            "{}",
            failures[0].error
        );
        assert_eq!(names(&install.ssh()), ["manager.toml"]);
        assert_eq!(install.configuration(), ["ssh"]);
    }

    set_mode(&file, 0o644);
    // What a run that was stopped left.
    std::fs::write(install.dotfiles().join(".ssh.toml.zap-ng-unfinished"), "#").unwrap();
    assert_eq!(install.start(false), []);
    assert!(link.is_symlink());
    assert_eq!(names(&install.dotfiles()), ["ssh.toml"]);
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
    assert!(std::fs::read_to_string(&file).unwrap().starts_with(mine));
    let document = load_profiles(&install.ssh()).unwrap();
    assert_eq!(document.options.show_recent_profiles, 9);
    assert_eq!(document.group_path("f2"), ["prod", "eu"]);
    assert!(document.credential("c1").is_some());
    assert_eq!(document.profiles.len(), 3);
}

#[test]
fn hosts_are_not_added_through_a_linked_profiles_directory() {
    let Some(install) = Install::with_database(LATEST_TABLES) else {
        return;
    };
    let directory = install.dotfiles().join("ssh");
    std::fs::create_dir_all(directory.join("profiles")).unwrap();
    std::fs::write(directory.join("manager.toml"), "# mine\n").unwrap();
    symlink(&directory, install.ssh()).unwrap();
    let failures = install.start(false);
    let steps: Vec<u32> = failures.iter().map(|failure| failure.step).collect();
    // Which hosts there are is needed to delete their old passphrases, too.
    assert_eq!(steps, [2, 5]);
    for failure in &failures {
        assert!(
            failure.error.starts_with("ssh/profiles: "),
            "{}",
            failure.error
        );
    }
    assert!(install.ssh().is_symlink());
    assert_eq!(install.configuration(), ["ssh"]);
    assert_eq!(names(&directory), ["manager.toml", "profiles"]);
    assert_eq!(
        std::fs::read_to_string(directory.join("manager.toml")).unwrap(),
        "# mine\n"
    );
}

#[test]
fn old_passphrases_of_credentials_in_a_linked_manager_file_are_deleted_once() {
    let Some(mut install) = Install::new() else {
        return;
    };
    install.keychain = Arc::new(Keychain {
        own: Service::with(&[
            "mine:passphrase",
            "mine:onekey_password",
            "other:passphrase",
        ]),
        ..Default::default()
    });
    let file = install.dotfiles().join("ssh.toml");
    let text =
        "[[credentials]]\nid = \"mine\"\nlabel = \"ops\"\nusername = \"ops\"\nkind = \"key\"\n";
    std::fs::write(&file, text).unwrap();
    // It is only read.
    set_mode(&file, 0o444);
    std::fs::create_dir(install.ssh()).unwrap();
    let link = install.ssh().join("manager.toml");
    symlink(&file, &link).unwrap();

    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "5");
    let keychain = &install.keychain;
    assert_eq!(
        keychain.own.accounts(),
        ["mine:onekey_password", "other:passphrase"]
    );
    assert!(link.is_symlink());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);

    assert_eq!(install.start(false), []);
    assert_eq!(keychain.deletions.load(Ordering::SeqCst), 1);
}

/// A profile whose file the plugin can't open has an id all the same, and its old passphrase
/// would be left behind for good.
#[test]
fn old_passphrases_stay_until_every_linked_profile_can_be_read() {
    let Some(mut install) = Install::new() else {
        return;
    };
    let accounts = ["here:passphrase", "linked:passphrase"];
    install.keychain = Arc::new(Keychain {
        own: Service::with(&accounts),
        ..Default::default()
    });
    let profiles = install.ssh().join("profiles");
    std::fs::create_dir_all(profiles.join("here")).unwrap();
    std::fs::write(profiles.join("here/profile.toml"), "id = \"here\"\n").unwrap();
    let linked = install.dotfiles().join("linked");
    std::fs::create_dir(&linked).unwrap();
    let text = "id = \"linked\"\nname = \"linked\"\nhost = \"linked.lan\"\n";
    std::fs::write(linked.join("profile.toml"), text).unwrap();
    let start_failing = |shown: &str| {
        let failures = install.start(false);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert_eq!(
            (failures[0].step, failures[0].part.as_str()),
            (5, "ssh-passphrases")
        );
        let error = &failures[0].error;
        assert!(error.starts_with(shown), "{error}");
        assert_eq!(install.record(), "4");
        assert_eq!(install.keychain.own.accounts(), accounts);
    };

    // The file is a link.
    let directory = profiles.join("linked");
    std::fs::create_dir(&directory).unwrap();
    symlink(linked.join("profile.toml"), directory.join("profile.toml")).unwrap();
    assert!(
        load_profiles(&install.ssh())
            .unwrap()
            .profile("linked")
            .is_some()
    );
    start_failing("ssh/profiles/linked/profile.toml: ");
    // Its directory is one.
    std::fs::remove_dir_all(&directory).unwrap();
    symlink(&linked, &directory).unwrap();
    start_failing("ssh/profiles/linked: ");
    assert_eq!(install.keychain.deletions.load(Ordering::SeqCst), 0);

    std::fs::remove_file(&directory).unwrap();
    std::fs::rename(&linked, &directory).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(install.record(), "5");
    assert!(install.keychain.own.accounts().is_empty());
}
