// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Offering, on a start, to import a Zap install through the plugin `import-zap`.
//!
//! The import replaces the files ZapNG works with, so it doesn't run while they are open: on
//! accepting, the call is left for the next start and ZapNG restarts.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use warpui::clipboard::ClipboardContent;
use warpui::modals::{AlertDialogWithCallbacks, AppModalCallback, ModalButton};
use warpui::ViewContext;

use super::{defer_call, work_dir, DeferredCall, Plugins};
use crate::workspace::Workspace;

pub(super) const PLUGIN_ID: &str = "import-zap";

/// The keychain service Zap stored its secrets under.
pub(super) const ZAP_KEYCHAIN_SERVICE: &str = "dev.zap.Zap";

/// The settings whose value Zap wrote under a name of its own, where ZapNG reads Warp's: the
/// setting's path in `settings.toml`, the value Zap wrote and the value ZapNG reads. Zap named
/// the choice of its own editor `zap`.
const ZAP_SETTING_VALUES: &[(&str, &str, &str)] = &[
    ("code.editor.open_file_editor", "zap", "warp"),
    ("code.editor.open_code_panels_file_editor", "zap", "warp"),
];

/// The file whose presence says the user is not to be asked (again).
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

/// Leaves the import for the next start and restarts, with what was chosen for the sync.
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
        Ok(()) => crate::restart::restart_app(app),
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

thread_local! {
    /// A dialog to show when the one on screen has closed: a button of a dialog can't show the
    /// next one itself, since the dialog is still being closed while its button runs.
    static NEXT_DIALOG: RefCell<Option<AlertDialogWithCallbacks<AppModalCallback>>> =
        const { RefCell::new(None) };
}

/// The dialog the one just closed left to be shown, if any.
pub fn take_next_dialog() -> Option<AlertDialogWithCallbacks<AppModalCallback>> {
    NEXT_DIALOG.with(|next| next.borrow_mut().take())
}

/// Asks what becomes of the gist Zap synced to: ZapNG names its gist otherwise than Zap.
fn sync_dialog() -> AlertDialogWithCallbacks<AppModalCallback> {
    AlertDialogWithCallbacks::for_app(
        crate::t!("zap-import-sync-title"),
        crate::t!("zap-import-offer-sync-body"),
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
            // Nothing is noted: the question comes again on the next start.
            ModalButton::for_app(crate::t!("zap-import-offer-later"), |_| {}),
        ],
        |_| {},
    )
}

/// The file that says an import has run and the user is still to be told how to remove what
/// Zap left: its first line is how many errors the import had, the others are Zap's directories.
const REMOVAL_PENDING_FILE_NAME: &str = "removal-pending";

fn removal_pending_file() -> std::path::PathBuf {
    work_dir().join(PLUGIN_ID).join(REMOVAL_PENDING_FILE_NAME)
}

/// Notes, after an import, what to tell the user on this start: `answer` is the plugin's report
/// and `directories` are Zap's directories, relative to the home directory.
pub(super) fn mark_removal_pending(answer: &str, directories: &[String]) {
    let errors = serde_json::from_str::<serde_json::Value>(answer)
        .ok()
        .and_then(|report| report.get("errors")?.as_array().map(Vec::len))
        .unwrap_or(0);
    let mut text = errors.to_string();
    for directory in directories {
        text.push('\n');
        text.push_str(directory);
    }
    let path = removal_pending_file();
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text));
    if let Err(error) = result {
        log::warn!("Can't write {}: {error}", path.display());
    }
}

/// The shell command that removes `directories`, which are relative to the home directory.
fn removal_command(directories: &[&str]) -> String {
    let mut command = "rm -rf --".to_owned();
    for directory in directories {
        // Inside double quotes only these four keep a meaning to the shell.
        let escaped: String = directory
            .chars()
            .flat_map(|c| {
                matches!(c, '"' | '\\' | '$' | '`')
                    .then_some('\\')
                    .into_iter()
                    .chain(std::iter::once(c))
            })
            .collect();
        command.push_str(&format!(" \"$HOME/{escaped}\""));
    }
    command
}

/// What an import left to be told: how many errors it had and the command that removes Zap's
/// directories. `None` when no import ran before this start.
fn take_removal_pending() -> Option<(usize, String)> {
    let path = removal_pending_file();
    let text = std::fs::read_to_string(&path).ok()?;
    // Removed first, so that the user is told once.
    if let Err(error) = std::fs::remove_file(&path) {
        log::warn!("Can't remove {}: {error}", path.display());
        return None;
    }
    let mut lines = text.lines();
    let errors = lines.next()?.parse().ok()?;
    let directories: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
    if directories.is_empty() {
        return None;
    }
    Some((errors, removal_command(&directories)))
}

/// Tells the user that the import is done and how to remove what Zap left. ZapNG removes
/// nothing of Zap itself.
fn removal_dialog(errors: usize, command: String) -> AlertDialogWithCallbacks<AppModalCallback> {
    log::info!("Zap's files are removed with: {command}");
    let mut body = crate::t!("zap-import-done-body");
    if errors > 0 {
        body = format!(
            "{body}\n\n{}",
            crate::t!("zap-import-done-errors", count = errors)
        );
    }
    let body = format!("{body}\n\n{command}");
    AlertDialogWithCallbacks::for_app(
        crate::t!("zap-import-done-title"),
        body,
        vec![
            ModalButton::for_app(crate::t!("zap-import-done-copy"), move |app| {
                app.clipboard().write(ClipboardContent::plain_text(command))
            }),
            ModalButton::for_app(crate::t!("zap-import-done-close"), |_| {}),
        ],
        |_| {},
    )
}

/// After an import, gives the values Zap stored in the database under a name of its own the
/// name ZapNG reads: the tab the left panel showed, which Zap named `ZapDrive`. To be called
/// before the database is opened.
pub(super) fn rename_database_values() {
    use diesel::connection::SimpleConnection as _;
    use diesel::Connection as _;

    let path = crate::persistence::database_file_path();
    if !path.is_file() {
        return;
    }
    let result = diesel::sqlite::SqliteConnection::establish(&path.to_string_lossy())
        .map_err(anyhow::Error::from)
        .and_then(|mut conn| Ok(conn.batch_execute(RENAME_DATABASE_VALUES)?));
    if let Err(error) = result {
        log::warn!("Can't rename the values Zap stored in the database: {error:#}");
    }
}

const RENAME_DATABASE_VALUES: &str = r#"UPDATE panels
    SET left_panel = replace(
        left_panel,
        '"left_panel_displayed_tab":"ZapDrive"',
        '"left_panel_displayed_tab":"WarpDrive"'
    )
    WHERE left_panel LIKE '%"left_panel_displayed_tab":"ZapDrive"%';"#;

/// On the start after an import, tells how to remove what Zap left. Otherwise asks, when a Zap
/// install is found, whether to import it, until the user imports or says not to be asked again.
/// Looking for the install happens in the background; the question appears in the window that
/// was opened first.
pub fn offer_zap_import(ctx: &mut ViewContext<Workspace>) {
    if OFFERED_THIS_RUN.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Some((errors, command)) = take_removal_pending() {
        ctx.spawn(async {}, move |workspace, (), ctx| {
            workspace.show_native_modal(removal_dialog(errors, command), ctx);
        });
        return;
    }
    if asked_file().exists() {
        return;
    }
    look_and_offer(false, ctx);
}

/// Offers the import because the user asked for it in the plugin settings, also after "Don't
/// Ask Again" or an import, and says so when there is no Zap install to import.
pub fn offer_zap_import_again(ctx: &mut ViewContext<Workspace>) {
    look_and_offer(true, ctx);
}

/// Looks for a Zap install in the background and asks whether to import it. `on_request` says
/// the user asked for the import: there is then nothing to ask about the starts to come, and
/// finding no install is answered.
fn look_and_offer(on_request: bool, ctx: &mut ViewContext<Workspace>) {
    ctx.spawn(
        async { detect().map(|found| (found, zap_has_sync())) },
        move |workspace, found, ctx| {
            let found = match found {
                Some((found, has_sync)) if !found.is_empty() => Some(has_sync),
                Some(_) => {
                    if !on_request {
                        // Nothing to import, and nothing to look for on the starts to come.
                        mark_asked();
                    }
                    None
                }
                None => None,
            };
            let Some(has_sync) = found else {
                if on_request {
                    let dialog = AlertDialogWithCallbacks::for_app(
                        crate::t!("zap-import-none-title"),
                        crate::t!("zap-import-none-body"),
                        vec![ModalButton::for_app(
                            crate::t!("zap-import-done-close"),
                            |_| {},
                        )],
                        |_| {},
                    );
                    workspace.show_native_modal(dialog, ctx);
                }
                return;
            };
            let accept = if has_sync {
                ModalButton::for_app(crate::t!("zap-import-offer-continue"), |_| {
                    NEXT_DIALOG.with(|next| *next.borrow_mut() = Some(sync_dialog()));
                })
            } else {
                ModalButton::for_app(crate::t!("zap-import-offer-accept"), |app| {
                    start_import(SyncChoice::NoSync, app)
                })
            };
            let mut buttons = vec![accept];
            if !on_request {
                buttons.push(ModalButton::for_app(
                    crate::t!("zap-import-offer-never"),
                    |_| mark_asked(),
                ));
            }
            // The last button is the one Escape presses: nothing is noted, so the question
            // comes again on the next start.
            let later = if on_request {
                crate::t!("common-cancel")
            } else {
                crate::t!("zap-import-offer-later")
            };
            buttons.push(ModalButton::for_app(later, |_| {}));
            let dialog = AlertDialogWithCallbacks::for_app(
                crate::t!("zap-import-offer-title"),
                crate::t!("zap-import-offer-body"),
                buttons,
                |_| {},
            );
            workspace.show_native_modal(dialog, ctx);
        },
    );
}

#[cfg(test)]
#[path = "zap_import_tests.rs"]
mod tests;
