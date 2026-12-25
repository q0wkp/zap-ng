// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Imports a Zap install into ZapNG, and turns the configuration of earlier ZapNG versions into
//! the form ZapNG reads now ([`migrations`]).
//!
//! For the import, Zap's directories are copied to ZapNG's, the settings ZapNG keeps in
//! `zap-ng.toml` are moved there, the values Zap wrote under names of its own get the names
//! ZapNG reads, and the secrets saved in the keychain are copied to ZapNG's entry.
//!
//! Nothing of the Zap install is changed. Files ZapNG already has are replaced, so the import
//! is meant for a ZapNG that has not been used yet.

mod command_lists;
// The application names the profiles' directories by the same code.
#[path = "../../../crates/zap_ng_ssh_manager/src/profiles/directory_names.rs"]
mod directory_names;
mod import;
mod left_panel;
pub mod migrations;
pub mod progress;
mod ssh_hosts;
mod ssh_passphrases;
mod ssh_profiles;
#[cfg(test)]
mod test_support;

pub use import::{
    detect, import_files, import_settings, import_size, remove_unfinished_import, rename_values,
    split_settings, Report, DIRECTORIES, SECRET_SIZE,
};
pub use ssh_hosts::note_import;

#[cfg(target_arch = "wasm32")]
mod guest {
    use std::path::Path;

    use serde::Deserialize;

    wit_bindgen::generate!({
        path: "../../crates/zap_ng_plugin/wit",
        world: "plugin",
    });

    use zap_ng::plugin::host;

    use crate::migrations::{ConfigFile, ConfigFiles, Machine};
    use crate::progress::{Progress, SECRETS};

    /// The keychain service Zap stored its secrets under.
    const ZAP_KEYCHAIN_SERVICE: &str = "dev.zap.Zap";
    /// The secrets Zap stored there.
    const SECRET_KEYS: &[&str] = &[
        "AgentProviderSecrets",
        "AiApiKeys",
        "CloudSyncTokens",
        "ProxyPassword",
    ];

    /// What the application sends with the `import` hook.
    #[derive(Deserialize)]
    struct ImportRequest {
        /// The settings kept in `zap-ng.toml`: the path each had in Zap's `settings.toml`, and
        /// its path in `zap-ng.toml`.
        settings_routes: Vec<(String, String)>,
        /// The settings whose value Zap wrote under a name of its own: the setting's path in
        /// `settings.toml`, the value Zap wrote and the value ZapNG reads.
        #[serde(default)]
        settings_values: Vec<(String, String, String)>,
        /// The secrets the user chose not to import.
        #[serde(default)]
        skip_secrets: Vec<String>,
        /// Whether only the settings files are imported: no other file, and no secret.
        #[serde(default)]
        only_settings: bool,
    }

    /// The configuration files, as the host reads and writes them.
    struct HostConfigFiles;

    impl From<ConfigFile> for host::ConfigFile {
        fn from(file: ConfigFile) -> Self {
            match file {
                ConfigFile::Settings => Self::Settings,
                ConfigFile::ZapNg => Self::ZapNg,
                ConfigFile::SshProfiles => Self::SshProfiles,
                ConfigFile::SshManager => Self::SshManager,
                ConfigFile::ImportedSettings => Self::ImportedSettings,
            }
        }
    }

    impl ConfigFiles for HostConfigFiles {
        fn read(&self, file: ConfigFile) -> Result<Option<String>, String> {
            host::read_config_file(file.into())
        }

        fn replace(&self, files: &[(ConfigFile, String)]) -> Result<(), String> {
            let files: Vec<(host::ConfigFile, String)> = files
                .iter()
                .map(|(file, text)| ((*file).into(), text.clone()))
                .collect();
            host::replace_config_files(&files)
        }

        fn hold_stop(&self, held: bool) {
            host::hold_stop(held);
        }
    }

    struct ImportZap;

    impl Guest for ImportZap {
        fn handle(hook: String, payload: String) -> Result<String, String> {
            let home = Path::new("/home");
            let work_dir = Path::new("/work");
            let progress = Progress::new(&host::progress);
            match hook.as_str() {
                "detect" => {
                    let found = crate::detect(home);
                    serde_json::to_string(&found).map_err(|error| error.to_string())
                }
                // Empty when Zap has no settings file.
                "settings-modified" => Ok(host::config_file_modified(
                    host::ConfigFile::ImportedSettings,
                )?
                .map(|seconds| seconds.to_string())
                .unwrap_or_default()),
                "import" => {
                    let request: ImportRequest =
                        serde_json::from_str(&payload).map_err(|error| error.to_string())?;
                    let secrets: Vec<&str> = SECRET_KEYS
                        .iter()
                        .copied()
                        .filter(|key| {
                            !request.only_settings
                                && !request.skip_secrets.iter().any(|skipped| skipped == key)
                        })
                        .collect();
                    progress.plan(
                        crate::import_size((!request.only_settings).then_some(home))
                            + crate::SECRET_SIZE * secrets.len() as u64,
                    );
                    // Before the files, so that an import that is interrupted has said so.
                    let noted = if request.only_settings {
                        Ok(())
                    } else {
                        crate::note_import(work_dir)
                    };
                    let mut report = if request.only_settings {
                        crate::import_settings(
                            &HostConfigFiles,
                            &request.settings_routes,
                            &request.settings_values,
                            &progress,
                        )
                    } else {
                        crate::import_files(
                            home,
                            &HostConfigFiles,
                            &request.settings_routes,
                            &request.settings_values,
                            &progress,
                        )
                    };
                    if let Err(error) = noted {
                        report
                            .errors
                            .push(format!("the secrets of the SSH hosts: {error}"));
                    }
                    for key in secrets {
                        progress.begin(SECRETS);
                        match host::read_secret(ZAP_KEYCHAIN_SERVICE, key) {
                            Ok(Some(value)) => match host::write_secret(key, &value) {
                                Ok(()) => report.secrets += 1,
                                Err(error) => report.errors.push(format!("secret {key}: {error}")),
                            },
                            Ok(None) => {}
                            Err(error) => report.errors.push(format!("secret {key}: {error}")),
                        }
                        progress.advance(crate::SECRET_SIZE);
                    }
                    host::log(
                        host::LogLevel::Info,
                        &format!(
                            "imported {} files, {} settings moved to zap-ng.toml, {} values renamed, {} secrets, {} errors",
                            report.files,
                            report.settings_moved,
                            report.settings_renamed,
                            report.secrets,
                            report.errors.len()
                        ),
                    );
                    for error in &report.errors {
                        host::log(host::LogLevel::Warn, error);
                    }
                    serde_json::to_string(&report).map_err(|error| error.to_string())
                }
                "migrate" => {
                    // The migrations run after every import, one that was stopped included.
                    crate::remove_unfinished_import(home);
                    crate::migrations::migrate(
                        &Machine {
                            home,
                            work_dir,
                            user: &std::env::var("USER").unwrap_or_default(),
                            config_files: &HostConfigFiles,
                            progress: &progress,
                            copy_ssh_secret: &host::copy_ssh_secret,
                            copy_ssh_passphrase: &host::copy_ssh_passphrase,
                            delete_ssh_passphrases: &host::delete_ssh_passphrases,
                        },
                        &payload,
                    )
                }
                other => Err(format!("unknown hook {other}")),
            }
        }
    }

    export!(ImportZap);
}
