// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Restoring the factory settings: everything ZapNG wrote on this computer is removed, so that
//! the next start is that of a new install.
//!
//! The files can't be removed while ZapNG has them open and writes them again when it quits.
//! So the saved secrets are removed at once, a note is left for the next start, and ZapNG
//! restarts; the start that finds the note removes the files before it reads any of them.

use std::path::{Path, PathBuf};

use warpui::AppContext;
use warpui_extras::secure_storage::AppContextExt as _;

/// The file, in the state directory, that says the factory settings are to be restored on this
/// start.
const PENDING_FILE_NAME: &str = "factory-reset-pending";

fn pending_file() -> PathBuf {
    warp_core::paths::state_dir().join(PENDING_FILE_NAME)
}

/// The directories ZapNG keeps its settings, data, state and cache in.
fn directories() -> Vec<PathBuf> {
    use warp_core::paths;

    let mut directories: Vec<PathBuf> = [
        paths::warp_home_config_dir(),
        Some(paths::data_dir()),
        Some(paths::config_local_dir()),
        Some(paths::tui_config_local_dir()),
        Some(paths::state_dir()),
        paths::secure_state_dir(),
        Some(paths::cache_dir()),
    ]
    .into_iter()
    .flatten()
    .collect();
    #[cfg(target_os = "macos")]
    if let Some(home) = dirs::home_dir() {
        // What macOS keeps for the application by its bundle identifier.
        let bundle_id = warp_core::channel::ChannelState::app_id().to_string();
        directories.extend([
            home.join("Library/Caches").join(&bundle_id),
            home.join("Library/HTTPStorages").join(&bundle_id),
            home.join("Library/WebKit").join(&bundle_id),
            home.join("Library/Saved Application State")
                .join(format!("{bundle_id}.savedState")),
        ]);
    }
    directories.sort();
    directories.dedup();
    directories
}

/// Whether `directory` may be emptied: only a directory below the home directory, never the
/// home directory itself or a path that is not absolute, whatever the functions that name
/// ZapNG's directories return.
fn may_be_emptied(directory: &Path, home: &Path) -> bool {
    directory.is_absolute() && directory != home && directory.starts_with(home)
}

/// Removes what is in `directory`, but for what `keep` names, and the directory itself once it
/// is empty. Returns what could not be removed.
fn empty_directory(directory: &Path, keep: &dyn Fn(&Path) -> bool) -> Vec<String> {
    let mut failed = Vec::new();
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return failed,
        Err(error) => return vec![format!("{}: {error}", directory.display())],
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if keep(&path) {
            continue;
        }
        // A link is removed, not followed.
        let is_directory = entry.file_type().is_ok_and(|file_type| file_type.is_dir());
        let removed = if is_directory {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(error) = removed {
            failed.push(format!("{}: {error}", path.display()));
        }
    }
    // Fails while something was kept, which is as it should be.
    let _ = std::fs::remove_dir(directory);
    failed
}

/// Whether `path` is one of the log files, which stay: this start is already writing its own,
/// and they are no setting.
fn is_log_file(path: &Path, log_directory: Option<&Path>) -> bool {
    path.parent()
        .is_some_and(|parent| Some(parent) == log_directory)
        && path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().contains(".log"))
        && path.is_file()
}

/// Removes the secrets ZapNG saved in the system keychain.
fn remove_secrets(app: &mut AppContext) {
    // The SSH manager's are saved by server, under a service of their own.
    match zap_ng_ssh_manager::with_conn(|conn| {
        Ok(zap_ng_ssh_manager::SshRepository::list_nodes(conn)?)
    }) {
        Ok(nodes) => {
            let failed = zap_ng_ssh_manager::secrets::delete_secrets(
                nodes.iter().map(|node| node.id.as_str()),
            );
            if failed > 0 {
                log::warn!("{failed} secrets of the SSH manager could not be removed");
            }
        }
        Err(error) => log::warn!("Can't list the SSH servers to remove their secrets: {error:#}"),
    }
    // The SSH profiles' are saved under the ids of the profiles, the shared credentials and
    // the keys.
    use zap_ng_ssh_manager::profiles::{PROFILES_FILE_NAME, load_profiles, sync::secret_slots};
    use zap_ng_ssh_manager::secrets::SshSecretStore as _;
    match load_profiles(&warp_core::paths::config_local_dir().join(PROFILES_FILE_NAME)) {
        Ok(document) => {
            for (owner, kind) in secret_slots(&document) {
                if let Err(error) = zap_ng_ssh_manager::KeychainSecretStore.delete(&owner, kind) {
                    log::warn!("A secret of an SSH profile could not be removed: {error}");
                }
            }
        }
        Err(error) => log::warn!("Can't read the SSH profiles to remove their secrets: {error}"),
    }
    if let Err(error) = app.secure_storage().remove_all_values() {
        log::warn!("Can't remove the saved secrets: {error}");
    }
}

/// Restores the factory settings: removes the saved secrets, leaves the rest for the next
/// start, and restarts ZapNG. Returns an error, with nothing removed, when the note for the
/// next start can't be written.
pub fn restore_factory_settings(app: &mut AppContext) -> std::io::Result<()> {
    let path = pending_file();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, "")?;
    remove_secrets(app);
    crate::restart::restart_app(app);
    Ok(())
}

/// Finishes restoring the factory settings, when the last run left that for this start. To be
/// called before anything opens the settings or the database.
pub fn run_pending() {
    let path = pending_file();
    if !path.exists() {
        return;
    }
    // Removed first, so that a failure is not met again on every start.
    if let Err(error) = std::fs::remove_file(&path) {
        log::warn!("Can't remove {}: {error}", path.display());
        return;
    }
    let Some(home) = dirs::home_dir() else {
        log::warn!("No home directory: the factory settings are not restored");
        return;
    };
    let log_directory = warp_logging::log_directory().ok();
    let mut failed = Vec::new();
    for directory in directories() {
        if !may_be_emptied(&directory, &home) {
            log::warn!("Not removing {}", directory.display());
            continue;
        }
        failed.extend(empty_directory(&directory, &|path| {
            is_log_file(path, log_directory.as_deref())
        }));
    }
    #[cfg(target_os = "macos")]
    warpui_extras::user_preferences::user_defaults::remove_application_defaults();
    for failure in &failed {
        log::warn!("Not removed: {failure}");
    }
    log::info!(
        "The factory settings were restored; {} items could not be removed",
        failed.len()
    );
}

#[cfg(test)]
#[path = "factory_reset_tests.rs"]
mod tests;
