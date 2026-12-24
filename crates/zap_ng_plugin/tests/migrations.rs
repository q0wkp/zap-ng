// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Runs the migrations of the plugin in `plugins/import-zap`, as built for wasm32-wasip2, on a
//! made-up configuration, and reads the result as ZapNG does. Where that target isn't
//! installed the tests say so and pass.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use zap_ng_plugin::{
    Database, HostDirs, HostServices, MIGRATE_HOOK, MigrationFailure, Migrations, Plugin,
    PluginHost, run_migrations_again,
};
use zap_ng_ssh_manager::profiles::{ProfileStore, ProfilesDocument, load_profiles};

mod support;

const PROFILES: &str = include_str!("fixtures/ssh-profiles.toml");

struct NoKeychain;

impl HostServices for NoKeychain {
    fn read_secret(&self, _: &str, _: &str) -> Result<Option<String>, String> {
        panic!("a migration reads no secret")
    }

    fn write_secret(&self, _: &str, _: &str) -> Result<(), String> {
        panic!("a migration writes no secret")
    }
}

/// A home directory with an install in it.
struct Install {
    home: tempfile::TempDir,
    plugin: Plugin,
    placed: BTreeMap<String, Option<PathBuf>>,
    /// How often the plugin was called.
    calls: AtomicUsize,
}

impl Install {
    /// An install whose earlier version left `profiles` as its profiles file.
    fn with_profiles(profiles: &str) -> Option<Self> {
        let home = tempfile::tempdir().unwrap();
        let plugin = support::upgrade_assistant(home.path())?;
        let install = Self {
            home,
            plugin,
            placed: BTreeMap::new(),
            calls: AtomicUsize::new(0),
        };
        std::fs::create_dir_all(install.config()).unwrap();
        std::fs::write(install.single_file(), profiles).unwrap();
        Some(install)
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
            &Database::at(self.home.path().join("warp.sqlite")),
            |payload| {
                self.calls.fetch_add(1, Ordering::SeqCst);
                PluginHost::new(
                    HostDirs {
                        home: self.home.path().to_owned(),
                        work: self.work(),
                        placed: self.placed.clone(),
                    },
                    Arc::new(NoKeychain),
                )?
                .call(
                    &self.plugin,
                    MIGRATE_HOOK,
                    payload,
                    "",
                    Duration::from_secs(60),
                )
            },
        )
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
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
    assert_eq!(install.record(), "1");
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
    assert_eq!((install.record().as_str(), install.calls()), ("1", 0));

    run_migrations_again(&install.work(), "import-zap").unwrap();
    std::fs::write(install.single_file(), PROFILES).unwrap();
    assert_eq!(install.start(false), []);
    assert_eq!(
        by_id(load_profiles(&install.ssh()).unwrap()),
        read_single_file(PROFILES)
    );
    assert_eq!((install.record().as_str(), install.calls()), ("1", 1));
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
