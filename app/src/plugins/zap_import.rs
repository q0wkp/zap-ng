// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Offering, on the first start, to import a Zap install through the plugin `import-zap`.
//!
//! The import replaces the files ZapNG works with, so it doesn't run while they are open: on
//! accepting, the call is left for the next start and ZapNG quits.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use warpui::modals::{AlertDialogWithCallbacks, ModalButton};
use warpui::platform::TerminationMode;
use warpui::ViewContext;

use super::{defer_call, work_dir, DeferredCall, Plugins};
use crate::workspace::Workspace;

pub(super) const PLUGIN_ID: &str = "import-zap";

/// The keychain service Zap stored its secrets under.
pub(super) const ZAP_KEYCHAIN_SERVICE: &str = "dev.zap.Zap";

/// The file whose presence says the user was asked already.
/// The settings whose value Zap wrote under a name of its own, where ZapNG reads Warp's: the
/// setting's path in `settings.toml`, the value Zap wrote and the value ZapNG reads. Zap named
/// the choice of its own editor `zap`.
const ZAP_SETTING_VALUES: &[(&str, &str, &str)] = &[
    ("code.editor.open_file_editor", "zap", "warp"),
    ("code.editor.open_code_panels_file_editor", "zap", "warp"),
];

const ASKED_FILE_NAME: &str = "asked";

/// How long looking for a Zap install may take.
const DETECT_TIMEOUT: Duration = Duration::from_secs(60);

/// Whether a window of this run already looks for a Zap install.
static OFFERED_THIS_RUN: AtomicBool = AtomicBool::new(false);

/// The key Zap kept the tokens of its sync under, in its keychain service.
const SYNC_TOKENS_KEY: &str = "CloudSyncTokens";

/// The file that holds what the user chose to do with the gist Zap synced to.
const GIST_CHOICE_FILE_NAME: &str = "gist-choice";

fn gist_choice_file() -> std::path::PathBuf {
    work_dir().join(PLUGIN_ID).join(GIST_CHOICE_FILE_NAME)
}

/// What the user chose, when importing, to do with the gist Zap synced to: ZapNG names its gist
/// otherwise, so it only finds what Zap synced when that gist is renamed or copied. `None` when
/// nothing was imported or the sync was left out.
pub fn zap_gist_takeover() -> Option<zap_ng_sync::Takeover> {
    match std::fs::read_to_string(gist_choice_file()).ok()?.trim() {
        "rename" => Some(zap_ng_sync::Takeover::Rename),
        "copy" => Some(zap_ng_sync::Takeover::Copy),
        _ => None,
    }
}

/// What to do with Zap's sync when importing.
#[derive(Clone, Copy)]
enum SyncChoice {
    /// Zap had no sync set up: nothing to choose.
    NoSync,
    /// A gist of ZapNG's own is made from Zap's.
    Copy,
    /// Zap's gist becomes ZapNG's.
    Rename,
    /// The tokens of the sync are not imported.
    Leave,
}

/// Whether Zap has the tokens of a sync saved.
fn zap_has_sync() -> bool {
    use zap_ng_plugin::HostServices as _;
    matches!(
        super::AppHostServices.read_secret(ZAP_KEYCHAIN_SERVICE, SYNC_TOKENS_KEY),
        Ok(Some(tokens)) if !tokens.trim().is_empty() && tokens.trim() != "{}"
    )
}

/// Leaves the import for the next start and quits, with what was chosen for the sync.
fn start_import(choice: SyncChoice, app: &mut warpui::AppContext) {
    mark_asked();
    let (gist_choice, skip_secrets): (Option<&str>, &[&str]) = match choice {
        SyncChoice::NoSync => (None, &[]),
        SyncChoice::Copy => (Some("copy"), &[]),
        SyncChoice::Rename => (Some("rename"), &[]),
        SyncChoice::Leave => (None, &[SYNC_TOKENS_KEY]),
    };
    if let Some(gist_choice) = gist_choice {
        let path = gist_choice_file();
        let result = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, gist_choice));
        if let Err(error) = result {
            log::warn!("Can't write {}: {error}", path.display());
        }
    }
    let payload = serde_json::json!({
        "settings_routes": crate::settings::zap_ng_file::ZAP_NG_SETTINGS,
        "settings_values": ZAP_SETTING_VALUES,
        "skip_secrets": skip_secrets,
    });
    match defer_call(DeferredCall {
        plugin: PLUGIN_ID.to_owned(),
        hook: "import".to_owned(),
        payload: payload.to_string(),
    }) {
        Ok(()) => app.terminate_app(TerminationMode::ForceTerminate, None),
        Err(error) => log::warn!("Can't leave the import for the next start: {error:#}"),
    }
}

/// The file that says an import has run and the SSH manager's secrets are still to be copied.
const SSH_SECRETS_PENDING_FILE_NAME: &str = "ssh-secrets-pending";

fn ssh_secrets_pending_file() -> std::path::PathBuf {
    work_dir()
        .join(PLUGIN_ID)
        .join(SSH_SECRETS_PENDING_FILE_NAME)
}

/// Notes that the import has run. The SSH manager's secrets are keyed by the servers of the
/// imported database, which is not open yet, so they are copied later in the start.
pub(super) fn mark_ssh_secrets_pending() {
    let path = ssh_secrets_pending_file();
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, ""));
    if let Err(error) = result {
        log::warn!("Can't write {}: {error}", path.display());
    }
}

/// After an import, copies the passwords and passphrases Zap saved for the imported SSH servers
/// to where ZapNG keeps them. To be called once the SSH manager's database is set up.
pub fn import_ssh_secrets() {
    let path = ssh_secrets_pending_file();
    if !path.exists() {
        return;
    }
    // Removed first, so that a failure is not met again on every start.
    if let Err(error) = std::fs::remove_file(&path) {
        log::warn!("Can't remove {}: {error}", path.display());
        return;
    }
    let nodes = match zap_ng_ssh_manager::with_conn(|conn| {
        Ok(zap_ng_ssh_manager::SshRepository::list_nodes(conn)?)
    }) {
        Ok(nodes) => nodes,
        Err(error) => {
            log::warn!("Can't list the imported SSH servers: {error:#}");
            return;
        }
    };
    match zap_ng_ssh_manager::secrets::copy_secrets_from_service(
        zap_ng_ssh_manager::secrets::ZAP_SERVICE,
        nodes.iter().map(|node| node.id.as_str()),
    ) {
        Ok(copied) => log::info!("Imported {copied} secrets of the SSH manager"),
        Err(error) => log::warn!("Can't import the SSH manager's secrets: {error}"),
    }
}

fn asked_file() -> std::path::PathBuf {
    work_dir().join(PLUGIN_ID).join(ASKED_FILE_NAME)
}

fn mark_asked() {
    let path = asked_file();
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, ""));
    if let Err(error) = result {
        log::warn!("Can't write {}: {error}", path.display());
    }
}

/// The directories of a Zap install on this machine, as the plugin finds them; `None` when the
/// plugin could not be asked.
fn detect() -> Option<Vec<String>> {
    let found = Plugins::load()
        .and_then(|plugins| plugins.call(PLUGIN_ID, "detect", "", DETECT_TIMEOUT))
        .and_then(|answer| Ok(serde_json::from_str::<Vec<String>>(&answer)?));
    match found {
        Ok(found) => Some(found),
        Err(error) => {
            // Without the plugin there is nothing to offer.
            log::info!("Not looking for a Zap install: {error:#}");
            None
        }
    }
}

/// Asks once, when a Zap install is found, whether to import it. Looking for it happens in the
/// background; the question appears in the window that was opened first.
pub fn offer_zap_import(ctx: &mut ViewContext<Workspace>) {
    if OFFERED_THIS_RUN.swap(true, Ordering::Relaxed) || asked_file().exists() {
        return;
    }
    ctx.spawn(
        async { detect().map(|found| (found, zap_has_sync())) },
        |workspace, found, ctx| {
            let Some((found, has_sync)) = found else {
                return;
            };
            if found.is_empty() {
                // Nothing to import, and nothing to look for on the starts to come.
                mark_asked();
                return;
            }
            let decline =
                ModalButton::for_app(crate::t!("zap-import-offer-decline"), |_| mark_asked());
            let dialog = if has_sync {
                // ZapNG names its gist otherwise than Zap, so the user says what becomes of it.
                AlertDialogWithCallbacks::for_app(
                    crate::t!("zap-import-offer-title"),
                    format!(
                        "{}\n\n{}",
                        crate::t!("zap-import-offer-body"),
                        crate::t!("zap-import-offer-sync-body")
                    ),
                    vec![
                        ModalButton::for_app(crate::t!("zap-import-offer-sync-copy"), |app| {
                            start_import(SyncChoice::Copy, app)
                        }),
                        ModalButton::for_app(crate::t!("zap-import-offer-sync-rename"), |app| {
                            start_import(SyncChoice::Rename, app)
                        }),
                        ModalButton::for_app(crate::t!("zap-import-offer-sync-leave"), |app| {
                            start_import(SyncChoice::Leave, app)
                        }),
                        decline,
                    ],
                    |_| {},
                )
            } else {
                AlertDialogWithCallbacks::for_app(
                    crate::t!("zap-import-offer-title"),
                    crate::t!("zap-import-offer-body"),
                    vec![
                        ModalButton::for_app(crate::t!("zap-import-offer-accept"), |app| {
                            start_import(SyncChoice::NoSync, app)
                        }),
                        decline,
                    ],
                    |_| {},
                )
            };
            workspace.show_native_modal(dialog, ctx);
        },
    );
}
