// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The application's side of plugins (`crates/zap_ng_plugin`): where they are found, what
//! `zap-ng.toml` says about them, and the services the host can't provide by itself.
//!
//! Plugins shipped with ZapNG are in the bundled resources, the user's own in the `plugins`
//! directory of the configuration directory in the home directory. `zap-ng.toml` can turn one on
//! or off and configure it; the plugin settings turn one on or off too, and start what a plugin
//! offers there (the `actions` of its manifest):
//!
//! ```toml
//! [plugins.import-zap]
//! enabled = false
//!
//! [plugins.import-zap.config]
//! key = "value"
//! ```

mod runs;
mod startup;
mod zap_import;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use anyhow::{Context as _, Result, anyhow};
pub use runs::{PluginRun, PluginRuns};
use serde::{Deserialize, Serialize};
pub use startup::{Follow, run_window};
use startup::{Task, follow};
use warp_core::channel::ChannelState;
use warpui_extras::secure_storage;
pub use zap_import::{
    offer_zap_import, offer_zap_import_again, take_next_dialog, zap_gist_takeover,
};
use zap_ng_plugin::{
    ConfigPaths, Database, HostDirs, HostServices, MIGRATE_HOOK, MigrationFailure, Migrations,
    Plugin, PluginHost, PrivateFiles, Run, discover, load_order, run_migrations_again,
};
pub use zap_ng_plugin::{Origin, RunState, SkipReason, Stopped};
use zap_ng_ssh_manager::SshSecretStoreError;
use zap_ng_ssh_manager::profiles::{MANAGER_FILE_NAME, SSH_DIRECTORY_NAME};

/// The file, in the plugins' working directory, of the calls to make on the next start.
const DEFERRED_CALLS_FILE_NAME: &str = "deferred-calls.json";

/// The directory holding one working directory per plugin.
fn work_dir() -> PathBuf {
    warp_core::paths::state_dir().join("plugins")
}

/// What `zap-ng.toml` says about plugins.
#[derive(Default)]
struct PluginSettings {
    enabled: HashMap<String, bool>,
    /// Each plugin's `config` table, as TOML text.
    config: HashMap<String, String>,
}

impl PluginSettings {
    fn read() -> Self {
        let mut settings = Self::default();
        let path = crate::settings::zap_ng_file::zap_ng_settings_file_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return settings;
        };
        let table: toml::Table = match text.parse() {
            Ok(table) => table,
            Err(error) => {
                log::warn!(
                    "Can't read the plugin settings of {}: {error}",
                    path.display()
                );
                return settings;
            }
        };
        let Some(plugins) = table.get("plugins").and_then(toml::Value::as_table) else {
            return settings;
        };
        for (id, plugin) in plugins {
            if let Some(enabled) = plugin.get("enabled").and_then(toml::Value::as_bool) {
                settings.enabled.insert(id.clone(), enabled);
            }
            if let Some(config) = plugin.get("config").and_then(toml::Value::as_table) {
                settings.config.insert(id.clone(), config.to_string());
            }
        }
        settings
    }
}

/// The keychain, for plugins that were given it.
struct AppHostServices;

impl AppHostServices {
    /// Where the application named by a keychain service keeps secrets on Linux when there is
    /// no secret service. Zap's is known; no other application's is.
    fn fallback_dir(service: &str) -> Option<PathBuf> {
        if !cfg!(any(target_os = "linux", target_os = "freebsd")) {
            return None;
        }
        if service == ChannelState::data_domain() {
            Some(warp_core::paths::state_dir())
        } else if service == zap_import::ZAP_KEYCHAIN_SERVICE {
            dirs::home_dir().map(|home| home.join(".local/state/zap"))
        } else {
            None
        }
    }
}

impl HostServices for AppHostServices {
    fn read_secret(&self, service: &str, key: &str) -> Result<Option<String>, String> {
        match secure_storage::open(service, Self::fallback_dir(service)).read_value(key) {
            Ok(value) => Ok(Some(value)),
            Err(secure_storage::Error::NotFound) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn write_secret(&self, key: &str, value: &str) -> Result<(), String> {
        let service = ChannelState::data_domain();
        secure_storage::open(&service, Self::fallback_dir(&service))
            .write_value(key, value)
            .map_err(|error| error.to_string())
    }

    fn copy_ssh_secret(&self, service: &str, key: &str) -> Result<bool, String> {
        was_copied(zap_ng_ssh_manager::secrets::copy_secret(service, key))
    }

    fn copy_ssh_passphrase(&self, service: &str, id: &str, key_path: &str) -> Result<bool, String> {
        use zap_ng_ssh_manager::profiles::import_passphrase;
        use zap_ng_ssh_manager::secrets::read_secret_of;
        use zap_ng_ssh_manager::{KeychainSecretStore, SecretKind};

        was_copied(import_passphrase(&KeychainSecretStore, key_path, || {
            read_secret_of(service, id, SecretKind::Passphrase)
        }))
    }

    fn delete_ssh_passphrases(&self, ids: &[String]) -> Result<(), String> {
        use zap_ng_ssh_manager::profiles::old_passphrase_slots;
        use zap_ng_ssh_manager::secrets::delete_unasked;

        delete_unasked(old_passphrase_slots(ids.iter().map(String::as_str)))
            .map_err(|error| error.to_string())
    }
}

/// Whether a secret of an SSH host was copied.
fn was_copied(result: Result<bool, SshSecretStoreError>) -> Result<bool, String> {
    match result {
        Ok(copied) => Ok(copied),
        // No keychain on this computer, or the user kept ZapNG out of it: there is nothing
        // to copy, on this start or a later one.
        Err(error @ SshSecretStoreError::NoBackend) => {
            log::warn!("A secret of an SSH host was not copied: {error}");
            Ok(false)
        }
        Err(error) => Err(error.to_string()),
    }
}

/// The plugins that are loaded, and the host that runs them.
pub struct Plugins {
    host: PluginHost,
    plugins: Vec<Plugin>,
    settings: PluginSettings,
}

/// The directory the user puts plugins into.
pub fn user_plugins_dir() -> Option<PathBuf> {
    warp_core::paths::warp_home_config_dir().map(|dir| dir.join("plugins"))
}

/// The directory of the plugins shipped with ZapNG.
fn bundled_plugins_dir() -> Option<PathBuf> {
    warp_core::paths::bundled_resources_dir().map(|dir| dir.join("bundled").join("plugins"))
}

/// The plugins on this machine, bundled ones first, and the directories that look like a plugin
/// but can't be used.
fn find() -> (Vec<Plugin>, Vec<zap_ng_plugin::Rejected>) {
    // Bundled plugins first: of two with the same id, the first one found is kept.
    let sources = [
        (bundled_plugins_dir(), Origin::Bundled),
        (user_plugins_dir(), Origin::User),
    ];
    let mut found = Vec::new();
    let mut unusable = Vec::new();
    for (dir, origin) in sources {
        let Some(dir) = dir else { continue };
        let (plugins, rejected) = discover(&dir, origin);
        found.extend(plugins);
        unusable.extend(rejected);
    }
    (found, unusable)
}

/// Something a plugin offers in the plugin settings, in the interface's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionInfo {
    pub hook: String,
    pub title: String,
    pub description: String,
}

/// A plugin as the plugin settings show it, its texts in the interface's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub origin: Origin,
    /// Whether the plugin is turned on, by the user or else by its manifest.
    pub enabled: bool,
    /// Why the plugin is not loaded; `None` for a loaded one.
    pub not_loaded: Option<SkipReason>,
    /// Why configuration of an earlier version could not be converted, on this start.
    pub migration_errors: Vec<String>,
    pub actions: Vec<ActionInfo>,
    pub settings: Vec<SettingInfo>,
}

/// Something of a plugin the user can turn on or off in the plugin settings, in the
/// interface's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingInfo {
    pub key: String,
    pub title: String,
    pub description: String,
    /// What the user set, or else the manifest's default.
    pub enabled: bool,
}

/// Whether the setting `key` is on in a plugin's `config` table, given as TOML text; `default`
/// when the table doesn't say.
fn setting_in(config: Option<&String>, key: &str, default: bool) -> bool {
    config
        .and_then(|config| config.parse::<toml::Table>().ok())
        .and_then(|config| config.get(key)?.as_bool())
        .unwrap_or(default)
}

/// Whether a setting of a plugin's manifest is on: what `zap-ng.toml` says, or else the
/// manifest's default. `false` for a plugin or a setting that doesn't exist.
pub fn setting_enabled(id: &str, key: &str) -> bool {
    let (found, _) = find();
    let Some(default) = found
        .iter()
        .find(|plugin| plugin.manifest.id == id)
        .and_then(|plugin| {
            plugin
                .manifest
                .settings
                .iter()
                .find(|setting| setting.key == key)
        })
        .map(|setting| setting.default)
    else {
        return false;
    };
    setting_in(PluginSettings::read().config.get(id), key, default)
}

/// A directory that looks like a plugin but can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnusablePlugin {
    /// The directory, with the home directory written as `~`.
    pub dir: String,
    pub reason: String,
}

/// Describes `found` for the plugin settings: `settings` is what the user set, `languages` the
/// interface's languages, the preferred one first.
fn describe(
    found: Vec<Plugin>,
    settings: &PluginSettings,
    languages: &[String],
) -> Vec<PluginInfo> {
    let enabled = &settings.enabled;
    let (_, skipped) = load_order(found.clone(), enabled);
    // Of two plugins with the same id only the first can be loaded, and the reason the second
    // is not is listed under the id they share.
    let mut seen = std::collections::HashSet::new();
    found
        .into_iter()
        .map(|plugin| {
            let first = seen.insert(plugin.manifest.id.clone());
            let not_loaded = skipped
                .iter()
                .find(|skipped| {
                    skipped.id == plugin.manifest.id
                        && (skipped.reason == SkipReason::SameId) != first
                })
                .map(|skipped| skipped.reason.clone());
            let manifest = plugin.manifest;
            PluginInfo {
                enabled: enabled
                    .get(&manifest.id)
                    .copied()
                    .unwrap_or(manifest.enabled_by_default),
                name: manifest.name.get(languages).to_owned(),
                version: manifest.version,
                description: manifest.description.get(languages).to_owned(),
                origin: plugin.origin,
                not_loaded,
                migration_errors: migration_failures()
                    .iter()
                    .filter(|(plugin, _)| *plugin == manifest.id)
                    .map(|(_, failure)| failure_text(failure).to_owned())
                    .collect(),
                actions: manifest
                    .actions
                    .iter()
                    .map(|action| ActionInfo {
                        hook: action.hook.clone(),
                        title: action.title.get(languages).to_owned(),
                        description: action.description.get(languages).to_owned(),
                    })
                    .collect(),
                settings: manifest
                    .settings
                    .iter()
                    .map(|setting| SettingInfo {
                        key: setting.key.clone(),
                        title: setting.title.get(languages).to_owned(),
                        description: setting.description.get(languages).to_owned(),
                        enabled: setting_in(
                            settings.config.get(&manifest.id),
                            &setting.key,
                            setting.default,
                        ),
                    })
                    .collect(),
                id: manifest.id,
            }
        })
        .collect()
}

/// The plugins on this machine and the directories that can't be used as one, for the plugin
/// settings.
pub fn list() -> (Vec<PluginInfo>, Vec<UnusablePlugin>) {
    let (found, unusable) = find();
    let languages: Vec<String> = crate::i18n::current_languages()
        .iter()
        .map(ToString::to_string)
        .collect();
    let plugins = describe(found, &PluginSettings::read(), &languages);
    let unusable = unusable
        .into_iter()
        .map(|rejected| UnusablePlugin {
            dir: warp_core::paths::home_relative_path(&rejected.dir),
            reason: rejected.reason,
        })
        .collect();
    (plugins, unusable)
}

/// Sets a switch of a plugin in the text of `zap-ng.toml`, keeping the rest as it is:
/// `[plugins.<id>] enabled`, or with a `setting` its `[plugins.<id>.config] <setting>`.
fn with_value(text: &str, id: &str, setting: Option<&str>, value: bool) -> Result<String> {
    let mut document: toml_edit::DocumentMut = text.parse()?;
    // Only the innermost table is written, no empty `[plugins]` above it.
    let implicit_table = || {
        let mut table = toml_edit::Table::new();
        table.set_implicit(true);
        toml_edit::Item::Table(table)
    };
    let plugins = document
        .entry("plugins")
        .or_insert_with(implicit_table)
        .as_table_mut()
        .ok_or_else(|| anyhow!("plugins is not a table"))?;
    let mut table = plugins
        .entry(id)
        .or_insert_with(|| match setting {
            Some(_) => implicit_table(),
            None => toml_edit::Item::Table(toml_edit::Table::new()),
        })
        .as_table_like_mut()
        .ok_or_else(|| anyhow!("plugins.{id} is not a table"))?;
    if setting.is_some() {
        table = table
            .entry("config")
            .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()))
            .as_table_like_mut()
            .ok_or_else(|| anyhow!("plugins.{id}.config is not a table"))?;
    }
    let key = setting.unwrap_or("enabled");
    match table.get_mut(key).and_then(toml_edit::Item::as_value_mut) {
        // A comment after the value stays.
        Some(existing) => {
            let decor = existing.decor().clone();
            *existing = value.into();
            *existing.decor_mut() = decor;
        }
        None => {
            table.insert(key, toml_edit::value(value));
        }
    }
    Ok(document.to_string())
}

/// Writes a switch of a plugin to `zap-ng.toml`. The caller has the settings read again, since
/// they hold that file in memory.
fn write_value(id: &str, setting: Option<&str>, value: bool) -> Result<()> {
    let path = crate::settings::zap_ng_file::zap_ng_settings_file_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("can't read {}", path.display())),
    };
    let text = with_value(&text, id, setting, value)
        .with_context(|| format!("can't change {}", path.display()))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("can't create {}", parent.display()))?;
    }
    std::fs::write(&path, text).with_context(|| format!("can't write {}", path.display()))
}

/// Turns a plugin on or off in `zap-ng.toml`.
pub fn set_enabled(id: &str, enabled: bool) -> Result<()> {
    write_value(id, None, enabled)
}

/// Turns a setting of a plugin on or off in `zap-ng.toml`.
pub fn set_setting(id: &str, key: &str, enabled: bool) -> Result<()> {
    write_value(id, Some(key), enabled)
}

/// Does `work`, which waits for a plugin, on a thread that may be held up for as long as it takes.
/// The application's own tasks have few threads, and what shows how the plugin is doing needs
/// them too.
pub async fn beside_the_tasks<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

/// Calls a plugin for the hook of one of its actions, with an empty payload, and returns what
/// it answered. Blocks until the plugin is done or `run` is stopped: to be called off the main
/// thread.
pub fn run_action(id: &str, hook: &str, run: &Run) -> Result<String> {
    let result = Plugins::load().and_then(|plugins| plugins.call(id, hook, "", run));
    run.end();
    result
}

/// The name of the plugin `id` in the interface's language.
fn name_of(id: &str) -> String {
    let (found, _) = find();
    found
        .iter()
        .find(|plugin| plugin.manifest.id == id)
        .map_or_else(|| id.to_owned(), shown_name)
}

fn shown_name(plugin: &Plugin) -> String {
    let languages: Vec<String> = crate::i18n::current_languages()
        .iter()
        .map(ToString::to_string)
        .collect();
    plugin.manifest.name.get(&languages).to_owned()
}

/// ZapNG's directories as a plugin's manifest names them, relative to the home directory, and
/// where each is on this machine: elsewhere under `XDG_CONFIG_HOME` and the like. The names
/// of the other system stand for nothing here.
fn placed_directories() -> BTreeMap<String, Option<PathBuf>> {
    use warp_core::paths;

    let macos = cfg!(target_os = "macos");
    [
        (".zap-ng", paths::warp_home_config_dir()),
        (".config/zap-ng", (!macos).then(paths::config_local_dir)),
        (".local/share/zap-ng", (!macos).then(paths::data_dir)),
        (".local/state/zap-ng", (!macos).then(paths::state_dir)),
        (
            "Library/Application Support/dev.q0wkp.zapng",
            macos.then(paths::state_dir),
        ),
    ]
    .map(|(name, directory)| (name.to_owned(), directory))
    .into()
}

fn host() -> Result<PluginHost> {
    let home = dirs::home_dir().ok_or_else(|| anyhow!("no home directory"))?;
    let config = warp_core::paths::config_local_dir();
    PluginHost::new(
        HostDirs {
            home: home.clone(),
            work: work_dir(),
            placed: placed_directories(),
            config_files: ConfigPaths {
                settings: config.join("settings.toml"),
                zap_ng: crate::settings::zap_ng_file::zap_ng_settings_file_path(),
                ssh_profiles: config.join("ssh-profiles.toml"),
                ssh_manager: config.join(SSH_DIRECTORY_NAME).join(MANAGER_FILE_NAME),
                imported_settings: home.join(zap_import::ZAP_SETTINGS_FILE),
            },
        },
        Arc::new(AppHostServices),
    )
}

/// The migrations that failed on this start, each with the id of its plugin.
static MIGRATION_FAILURES: OnceLock<Vec<(String, MigrationFailure)>> = OnceLock::new();

fn migration_failures() -> &'static [(String, MigrationFailure)] {
    MIGRATION_FAILURES.get().map_or(&[], Vec::as_slice)
}

/// Why a migration failed, in the interface's language where that is the user's own doing.
fn failure_text(failure: &'static MigrationFailure) -> &'static str {
    static STOPPED: OnceLock<String> = OnceLock::new();
    if failure.stopped {
        STOPPED.get_or_init(|| crate::t!("plugins-migration-stopped"))
    } else {
        &failure.error
    }
}

/// Why this part of the configuration, as an earlier version left it, could not be converted
/// on this start; `None` when it was, or there was nothing to convert. While there is a reason
/// the old files are still the user's only ones: what reads this part writes nothing.
pub fn migration_error(part: &str) -> Option<&'static str> {
    migration_failures()
        .iter()
        .find(|(_, failure)| failure.part == part)
        .map(|(_, failure)| failure_text(failure))
}

/// Whether ZapNG was never used on this computer: its directories hold nothing but this
/// start's log and the plugins' working directory.
fn is_new_install() -> bool {
    use warp_core::paths;

    let log_directory = warp_logging::log_directory().ok();
    let work_dir = work_dir();
    [
        paths::warp_home_config_dir(),
        Some(paths::config_local_dir()),
        Some(paths::data_dir()),
        Some(paths::state_dir()),
    ]
    .into_iter()
    .flatten()
    .filter_map(|directory| std::fs::read_dir(directory).ok())
    .flatten()
    .flatten()
    .map(|entry| entry.path())
    .all(|path| {
        path == work_dir || crate::factory_reset::is_log_file(&path, log_directory.as_deref())
    })
}

/// Converts what an earlier version left of ZapNG's configuration into the form this one
/// reads, through the migrations of the plugins shipped with ZapNG. To be called before
/// anything opens the settings or the database. Where nothing is left to convert this reads
/// the manifests and a small file, and loads no plugin.
///
/// Whether the user turned the plugin off is not asked: ZapNG reads the present form alone, so
/// the configuration would seem to be gone.
///
/// It takes as long as it needs, and `how` lets the user follow and stop it. Stopping leaves
/// every file as it was or converted, never a mix; the steps then count as failed, and are done
/// on the next start.
pub fn migrate_configuration(how: Follow) {
    let (plugins, rejected) = bundled_plugins_dir()
        .map(|directory| discover(&directory, Origin::Bundled))
        .unwrap_or_default();
    if plugins.is_empty() || !rejected.is_empty() {
        // A build that is run without its resources, or an incomplete install.
        log::warn!(
            "Plugins shipped with ZapNG are missing: configuration of an earlier version may \
             not be converted"
        );
    }
    let work_dir = work_dir();
    let database = Database::at(crate::persistence::database_file_path());
    let mut failures = Vec::new();
    for plugin in plugins {
        let migrations = Migrations::new(&plugin, &work_dir);
        if migrations.are_done() {
            continue;
        }
        let run = Run::default();
        let name = || shown_name(&plugin);
        let failed = follow(how, Task::Migration, &name, &run, || {
            migrations.run(is_new_install, &database, &run, |payload| {
                host()?.call(&plugin, MIGRATE_HOOK, payload, "", &run)
            })
        });
        failures.extend(
            failed
                .into_iter()
                .map(|failure| (plugin.manifest.id.clone(), failure)),
        );
    }
    let _ = MIGRATION_FAILURES.set(failures);
}

impl Plugins {
    /// Finds the plugins and decides which are loaded. Nothing of a plugin runs yet.
    pub fn load() -> Result<Self> {
        let settings = PluginSettings::read();

        let (found, unusable) = find();
        for rejected in unusable {
            log::warn!(
                "Not a usable plugin: {}: {}",
                rejected.dir.display(),
                rejected.reason
            );
        }
        let (plugins, skipped) = load_order(found, &settings.enabled);
        for skipped in skipped {
            log::info!("Plugin {} not loaded: {}", skipped.id, skipped.reason);
        }

        Ok(Self {
            host: host()?,
            plugins,
            settings,
        })
    }

    fn plugin(&self, id: &str) -> Option<&Plugin> {
        self.plugins.iter().find(|plugin| plugin.manifest.id == id)
    }

    /// Calls a loaded plugin for a hook its manifest subscribes to, as `run`.
    pub fn call(&self, id: &str, hook: &str, payload: &str, run: &Run) -> Result<String> {
        let plugin = self
            .plugin(id)
            .ok_or_else(|| anyhow!("the plugin {id} is not loaded"))?;
        if !plugin
            .manifest
            .hooks
            .iter()
            .any(|subscribed| subscribed == hook)
        {
            return Err(anyhow!("the plugin {id} does not take the hook {hook}"));
        }
        let config = self.settings.config.get(id).map_or("", String::as_str);
        self.host.call(plugin, hook, payload, config, run)
    }
}

/// A call to make on the next start, before the application reads its settings and data.
#[derive(Debug, Deserialize, Serialize)]
struct DeferredCall {
    plugin: String,
    hook: String,
    payload: String,
}

/// Leaves a call for the next start. A plugin that replaces the application's files, as an
/// import does, can't run while the application has them open.
fn defer_call(call: DeferredCall) -> Result<()> {
    let dir = work_dir();
    std::fs::create_dir_all(&dir).with_context(|| format!("can't create {}", dir.display()))?;
    let path = dir.join(DEFERRED_CALLS_FILE_NAME);
    let mut calls: Vec<DeferredCall> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    calls.push(call);
    std::fs::write(&path, serde_json::to_string(&calls)?)
        .with_context(|| format!("can't write {}", path.display()))
}

/// Makes the calls left for this start. To be called before the settings and the database are
/// opened, and before [`migrate_configuration`]. A call takes as long as it needs, and the user
/// can follow and stop it in a window of its own. One that failed or was stopped is logged and
/// not made again.
pub fn run_deferred_calls() {
    let path = work_dir().join(DEFERRED_CALLS_FILE_NAME);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    // Removed first, so that a call that fails, or never returns, is not made on every start.
    if let Err(error) = std::fs::remove_file(&path) {
        log::warn!("Can't remove {}: {error}", path.display());
        return;
    }
    let calls: Vec<DeferredCall> = match serde_json::from_str(&text) {
        Ok(calls) => calls,
        Err(error) => {
            log::warn!("Can't read the plugin calls left for this start: {error}");
            return;
        }
    };
    let plugins = match Plugins::load() {
        Ok(plugins) => plugins,
        Err(error) => {
            log::warn!("Can't load the plugins: {error:#}");
            return;
        }
    };
    for call in calls {
        let is_import =
            call.plugin == zap_import::PLUGIN_ID && call.hook == zap_import::IMPORT_HOOK;
        let run = Run::default();
        let name = || {
            plugins
                .plugin(&call.plugin)
                .map(shown_name)
                .unwrap_or_default()
        };
        let result = follow(Follow::Window, Task::Import, &name, &run, || {
            if is_import {
                // Said before the import, so that a crash during it does not lose it: the import
                // can bring files of an earlier form.
                match run_migrations_again(&work_dir(), &call.plugin, &run) {
                    Err(error) if error.is::<Stopped>() => return Err(error),
                    Err(error) => {
                        log::warn!("Can't have the migrations run after the import: {error:#}");
                    }
                    Ok(()) => {}
                }
            }
            // What a plugin copies may have been private.
            let _private = PrivateFiles::new();
            plugins.call(&call.plugin, &call.hook, &call.payload, &run)
        });
        match result {
            Ok(answer) => {
                log::info!("Plugin {} finished {}: {answer}", call.plugin, call.hook);
                if is_import {
                    zap_import::mark_imported();
                    if zap_import::is_settings_update(&call.payload) {
                        continue;
                    }
                    let run = Run::default();
                    let detect = || plugins.call(&call.plugin, "detect", "", &run);
                    let directories = follow(Follow::Window, Task::Import, &name, &run, detect)
                        .ok()
                        .and_then(|found| serde_json::from_str::<Vec<String>>(&found).ok())
                        .unwrap_or_default();
                    zap_import::mark_removal_pending(&answer, &directories);
                }
            }
            Err(error) => {
                if is_import && error.is::<Stopped>() {
                    zap_import::do_not_offer_on_this_start();
                }
                log::warn!("{error:#}");
            }
        }
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
