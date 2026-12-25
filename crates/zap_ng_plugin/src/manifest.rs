// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A plugin's manifest, `plugin.toml`, and finding the plugins in a directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use serde::Deserialize;

/// The name of the manifest file in a plugin's directory.
pub const MANIFEST_FILE_NAME: &str = "plugin.toml";

/// The hook a plugin's [`Migration`] steps are run by.
pub const MIGRATE_HOOK: &str = "migrate";

/// The version of the plugin interface this build offers (`wit/plugin.wit`).
pub const API_VERSION: &str = "0.1";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Unique among plugins; also the name of the plugin's table in `zap-ng.toml`.
    pub id: String,
    pub name: Text,
    pub version: String,
    #[serde(default)]
    pub description: Text,
    /// The version of the plugin interface the plugin was built for.
    pub api: String,
    /// The component, relative to the plugin's directory. A plugin that only provides
    /// something to other plugins may have none.
    #[serde(default)]
    pub wasm: Option<PathBuf>,
    /// The hooks the plugin is called for.
    #[serde(default)]
    pub hooks: Vec<String>,
    /// Names other plugins can require, such as `runtime:python`.
    #[serde(default)]
    pub provides: Vec<String>,
    /// Names that some enabled plugin must provide for this one to load.
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub capabilities: Capabilities,
    /// Whether the plugin runs when `zap-ng.toml` doesn't say.
    #[serde(default = "enabled_by_default")]
    pub enabled_by_default: bool,
    /// What the user can start from the plugin settings.
    #[serde(default)]
    pub actions: Vec<Action>,
    /// What the user can turn on or off in the plugin settings.
    #[serde(default)]
    pub settings: Vec<Setting>,
    /// The steps by which the plugin converts configuration of earlier versions, oldest first.
    /// Only those of the plugins shipped with the application are run.
    #[serde(default)]
    pub migrations: Vec<Migration>,
    /// The texts of the steps the plugin says it is at while it works, by their names.
    #[serde(default)]
    pub steps: BTreeMap<String, Text>,
}

/// One step of the hook [`MIGRATE_HOOK`].
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Migration {
    /// The step's number, which it keeps for good.
    pub step: u32,
    /// The part of the configuration it converts, by which the application knows where to say
    /// that it could not be converted.
    pub part: String,
    /// The tables of the application's database whose rows the step is given and may change.
    #[serde(default)]
    pub tables: Vec<String>,
}

/// A text of a manifest: the same in every language, or one for each language.
///
/// ```toml
/// name = "Zap Upgrade Assistant"
/// name = { en = "Zap Upgrade Assistant", zh-CN = "Zap 升级助手" }
/// ```
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Text {
    Same(String),
    /// By language tag, as `en` or `zh-CN`.
    ByLanguage(BTreeMap<String, String>),
}

impl Default for Text {
    fn default() -> Self {
        Self::Same(String::new())
    }
}

impl Text {
    /// The text in the first of `languages` it has; else the English one, else any.
    pub fn get(&self, languages: &[String]) -> &str {
        match self {
            Self::Same(text) => text,
            Self::ByLanguage(texts) => languages
                .iter()
                .find_map(|language| texts.get(language))
                .or_else(|| texts.get("en"))
                .or_else(|| texts.values().next())
                .map_or("", String::as_str),
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Same(text) => text.is_empty(),
            Self::ByLanguage(texts) => texts.values().all(String::is_empty),
        }
    }
}

/// Something of a plugin the user can start from the plugin settings: a button there calls
/// the plugin for `hook` with an empty payload and shows what it answers.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Action {
    /// The hook the plugin is called for; one of the manifest's `hooks`.
    pub hook: String,
    /// The button's text.
    pub title: Text,
    #[serde(default)]
    pub description: Text,
}

fn enabled_by_default() -> bool {
    true
}

/// What a plugin asks to reach beyond its own working directory.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    /// Directories to read, relative to the user's home directory.
    #[serde(default)]
    pub read: Vec<String>,
    /// Directories to read and write, relative to the user's home directory.
    #[serde(default)]
    pub write: Vec<String>,
    /// The system keychain, through the host's secret functions.
    #[serde(default)]
    pub secrets: bool,
    /// The hooks in which the plugin reads and replaces the application's configuration files
    /// through the host's functions, which follow a link out of the directories it was given.
    #[serde(default)]
    pub config_files: Vec<String>,
}

/// Something of a plugin the user can turn on or off: a switch in the plugin settings, whose
/// state is kept in the plugin's table of `zap-ng.toml` as `[plugins.<id>.config] <key>`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    /// The name in the plugin's configuration: lowercase letters, digits and underscores.
    pub key: String,
    /// What holds while the user has set nothing.
    pub default: bool,
    /// The switch's label.
    pub title: Text,
    #[serde(default)]
    pub description: Text,
}

impl Capabilities {
    pub fn is_empty(&self) -> bool {
        self.read.is_empty()
            && self.write.is_empty()
            && !self.secrets
            && self.config_files.is_empty()
    }
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self> {
        let manifest: Manifest = toml_edit::de::from_str(text)?;
        if manifest.id.is_empty()
            || !manifest
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            bail!(
                "the id {:?} must be lowercase letters, digits and hyphens",
                manifest.id
            );
        }
        if manifest.api != API_VERSION {
            bail!(
                "built for plugin interface {}, this ZapNG offers {API_VERSION}",
                manifest.api
            );
        }
        if let Some(wasm) = &manifest.wasm {
            if !is_inside(wasm) {
                bail!("wasm {wasm:?} must be a path inside the plugin's directory");
            }
        } else if !manifest.hooks.is_empty() {
            bail!("hooks need a wasm component to call");
        }
        if manifest.name.is_empty() {
            bail!("the name must not be empty");
        }
        for action in &manifest.actions {
            if !manifest.hooks.contains(&action.hook) {
                bail!(
                    "the action {:?} names a hook the manifest doesn't list",
                    action.hook
                );
            }
            if action.title.is_empty() {
                bail!("the action {:?} has no title", action.hook);
            }
        }
        for (index, setting) in manifest.settings.iter().enumerate() {
            let key = &setting.key;
            if key.is_empty()
                || !key
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            {
                bail!("the setting {key:?} must be lowercase letters, digits and underscores");
            }
            if manifest.settings[..index]
                .iter()
                .any(|other| other.key == *key)
            {
                bail!("the setting {key:?} is listed twice");
            }
            if setting.title.is_empty() {
                bail!("the setting {key:?} has no title");
            }
        }
        let mut last_step = 0;
        for migration in &manifest.migrations {
            if migration.step <= last_step {
                bail!("the migrations must be listed by rising step numbers, from 1");
            }
            last_step = migration.step;
            if migration.part.is_empty() {
                bail!("the migration {last_step} names no part of the configuration");
            }
            // The names go into statements as they are.
            if let Some(table) = migration.tables.iter().find(|table| {
                table.is_empty()
                    || !table
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            }) {
                bail!(
                    "the table {table:?} of the migration {last_step} must be lowercase letters, \
                     digits and underscores"
                );
            }
        }
        if last_step > 0 && !manifest.hooks.iter().any(|hook| hook == MIGRATE_HOOK) {
            bail!("migrations need the hook {MIGRATE_HOOK:?}");
        }
        for grant in manifest
            .capabilities
            .read
            .iter()
            .chain(&manifest.capabilities.write)
        {
            if grant.is_empty() || !is_inside(Path::new(grant)) {
                bail!("the directory {grant:?} must be a path inside the home directory");
            }
        }
        for hook in &manifest.capabilities.config_files {
            if !manifest.hooks.contains(hook) {
                bail!("the configuration files are asked for in {hook:?}, a hook not listed");
            }
        }
        Ok(manifest)
    }
}

/// Whether a relative path stays inside the directory it is joined to.
fn is_inside(path: &Path) -> bool {
    path.components()
        .all(|component| matches!(component, std::path::Component::Normal(_)))
        && path.components().next().is_some()
}

/// Where a plugin was found, which decides how far it is trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Shipped with ZapNG.
    Bundled,
    /// Put into the plugin directory by the user.
    User,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub origin: Origin,
}

impl Plugin {
    pub fn wasm_path(&self) -> Option<PathBuf> {
        self.manifest.wasm.as_ref().map(|wasm| self.dir.join(wasm))
    }
}

/// A directory that looked like a plugin but could not be used, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected {
    pub dir: PathBuf,
    pub reason: String,
}

/// Reads every plugin directly under `dir`: each subdirectory holding a manifest. A missing
/// `dir` holds no plugins.
pub fn discover(dir: &Path, origin: Origin) -> (Vec<Plugin>, Vec<Rejected>) {
    let mut plugins = Vec::new();
    let mut rejected = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (plugins, rejected);
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.join(MANIFEST_FILE_NAME).is_file())
        .collect();
    dirs.sort();
    for plugin_dir in dirs {
        let manifest = std::fs::read_to_string(plugin_dir.join(MANIFEST_FILE_NAME))
            .context("can't read the manifest")
            .and_then(|text| Manifest::parse(&text));
        match manifest {
            Ok(manifest) => plugins.push(Plugin {
                manifest,
                dir: plugin_dir,
                origin,
            }),
            Err(error) => rejected.push(Rejected {
                dir: plugin_dir,
                reason: format!("{error:#}"),
            }),
        }
    }
    (plugins, rejected)
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
