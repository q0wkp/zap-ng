// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Offering, on a start, to import a Zap install through the plugin `import-zap`.
//!
//! The import replaces the files ZapNG works with, so it doesn't run while they are open: on
//! accepting, the call is left for the next start and ZapNG restarts.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use warpui::ViewContext;
use warpui::clipboard::ClipboardContent;
use warpui::modals::{AlertDialogWithCallbacks, AppModalCallback, ModalButton};

use super::{DeferredCall, Plugins, defer_call, work_dir};
use crate::settings::zap_import::{ZapImportSettings, ZapImportSyncedGist};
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

/// The file that says a Zap install was imported. The time it was last written is when: Zap's
/// settings are offered again once they were modified after it.
const IMPORTED_FILE_NAME: &str = "imported";

/// The settings of the plugin's manifest: whether to ask, on a start, to import a Zap install
/// that was not imported yet, and to import Zap's settings again once they changed.
const ASK_TO_IMPORT: &str = "ask_to_import";
const ASK_TO_UPDATE: &str = "ask_to_update";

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    defer_import_and_restart(payload, app);
}

/// Leaves, for the next start, importing Zap's settings files again, and restarts. Nothing
/// else of Zap is copied.
fn start_settings_update(app: &mut warpui::AppContext) {
    let payload = serde_json::json!({
        "settings_routes": crate::settings::zap_ng_file::ZAP_NG_SETTINGS,
        "settings_values": ZAP_SETTING_VALUES,
        "only_settings": true,
    });
    defer_import_and_restart(payload, app);
}

fn defer_import_and_restart(payload: serde_json::Value, app: &mut warpui::AppContext) {
    match defer_call(DeferredCall {
        plugin: PLUGIN_ID.to_owned(),
        hook: "import".to_owned(),
        payload: payload.to_string(),
    }) {
        Ok(()) => crate::restart::restart_app(app),
        Err(error) => log::warn!("Can't leave the import for the next start: {error:#}"),
    }
}

/// Whether the payload of an `import` call asks for the settings files alone.
pub(super) fn is_settings_update(payload: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(payload)
        .ok()
        .and_then(|payload| payload.get("only_settings")?.as_bool())
        .unwrap_or(false)
}

/// The file that says an import has run and the imported SSH hosts are still to be taken in.
const SSH_SECRETS_PENDING_FILE_NAME: &str = "ssh-secrets-pending";

fn ssh_secrets_pending_file() -> std::path::PathBuf {
    work_dir()
        .join(PLUGIN_ID)
        .join(SSH_SECRETS_PENDING_FILE_NAME)
}

/// Notes that the import has run. The SSH hosts are in the imported database, which is not
/// in place yet, so they are taken in on the next start.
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

/// After an import, turns the SSH hosts, folders and shared credentials of the imported
/// database into SSH profiles and groups of the same ids, and copies the passwords and
/// passphrases Zap saved for them to where ZapNG keeps them, under those ids. To be called
/// once the SSH profiles are loaded.
pub fn import_ssh_hosts(ctx: &mut warpui::AppContext) {
    use warpui::SingletonEntity as _;

    let path = ssh_secrets_pending_file();
    if !path.exists() {
        return;
    }
    // Removed first, so that a failure is not met again on every start.
    if let Err(error) = std::fs::remove_file(&path) {
        log::warn!("Can't remove {}: {error}", path.display());
        return;
    }
    let Some(hosts) = crate::ssh_profiles::legacy_hosts_in_database() else {
        log::warn!("Can't read the imported SSH hosts");
        return;
    };
    let ids: Vec<String> = hosts.ids().map(str::to_string).collect();
    let added = crate::ssh_profiles::SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
        profiles.import_legacy_hosts(hosts, ctx)
    });
    log::info!(
        "Imported {added} SSH hosts, folders and shared credentials as profiles ({} found)",
        ids.len()
    );
    match zap_ng_ssh_manager::secrets::copy_secrets_from_service(
        zap_ng_ssh_manager::secrets::ZAP_SERVICE,
        ids.iter().map(String::as_str),
    ) {
        Ok(copied) => log::info!("Imported {copied} secrets of the SSH profiles"),
        Err(error) => log::warn!("Can't import the SSH profiles' secrets: {error}"),
    }
}

fn imported_file() -> std::path::PathBuf {
    work_dir().join(PLUGIN_ID).join(IMPORTED_FILE_NAME)
}

/// Notes that Zap's settings, as they are now, were imported or are not wanted.
pub(super) fn mark_imported() {
    let path = imported_file();
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, ""));
    if let Err(error) = result {
        log::warn!("Can't write {}: {error}", path.display());
    }
}

/// When Zap was imported, in seconds since 1970; `None` when it was not.
fn imported_at() -> Option<u64> {
    let modified = std::fs::metadata(imported_file()).ok()?.modified().ok()?;
    Some(
        modified
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs(),
    )
}

/// When Zap's settings were last modified, in seconds since 1970, as the plugin finds it;
/// `None` when Zap has no settings or the plugin could not be asked.
fn settings_modified() -> Option<u64> {
    Plugins::load()
        .and_then(|plugins| plugins.call(PLUGIN_ID, "settings-modified", "", DETECT_TIMEOUT))
        .inspect_err(|error| log::info!("Not looking at Zap's settings: {error:#}"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// Whether Zap's settings, last modified at `modified`, are to be offered again after an
/// import at `imported`: only when they were modified later.
fn settings_changed(imported: u64, modified: Option<u64>) -> bool {
    modified.is_some_and(|modified| modified > imported)
}

/// Turns off one of the plugin's questions for the starts to come.
fn stop_asking(setting: &str, app: &mut warpui::AppContext) {
    if let Err(error) = super::set_setting(PLUGIN_ID, setting, false) {
        log::warn!("{error:#}");
        return;
    }
    // The settings hold the changed file in memory, and would write their copy over it.
    let preferences = <settings::PublicPreferences as warpui::SingletonEntity>::as_ref(app);
    if let Err(error) = preferences.reload_from_disk() {
        log::warn!("Can't read the settings again: {error}");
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

/// The answer about Zap's sync that was kept for the imports to come, if one was.
fn kept_sync_choice(kept: ZapImportSyncedGist) -> Option<SyncChoice> {
    match kept {
        ZapImportSyncedGist::Ask => None,
        ZapImportSyncedGist::Copy => Some(SyncChoice::Copy),
        ZapImportSyncedGist::Rename => Some(SyncChoice::Rename),
        ZapImportSyncedGist::Leave => Some(SyncChoice::Leave),
    }
}

/// What the settings keep for an answer about Zap's sync.
fn sync_choice_to_keep(choice: SyncChoice) -> ZapImportSyncedGist {
    match choice {
        SyncChoice::NoSync => ZapImportSyncedGist::Ask,
        SyncChoice::Copy => ZapImportSyncedGist::Copy,
        SyncChoice::Rename => ZapImportSyncedGist::Rename,
        SyncChoice::Leave => ZapImportSyncedGist::Leave,
    }
}

/// Keeps `choice` as the answer about Zap's sync when the dialog's "Don't show again" box was
/// ticked, and starts the import with it.
fn answer_sync_question(choice: SyncChoice, keep: bool, app: &mut warpui::AppContext) {
    use settings::Setting as _;
    use warpui::SingletonEntity as _;

    if keep {
        ZapImportSettings::handle(app).update(app, |settings, ctx| {
            if let Err(error) = settings
                .synced_gist
                .set_value(sync_choice_to_keep(choice), ctx)
            {
                log::warn!("Can't keep the answer about Zap's sync: {error:#}");
            }
        });
    }
    start_import(choice, app);
}

/// Asks what becomes of the gist Zap synced to: ZapNG names its gist otherwise than Zap.
fn sync_dialog() -> AlertDialogWithCallbacks<AppModalCallback> {
    // The dialog says that its "Don't show again" box was ticked before the button runs.
    let keep = Rc::new(Cell::new(false));
    let answer = |title: String, choice: SyncChoice| {
        let keep = keep.clone();
        ModalButton::for_app(title, move |app| {
            answer_sync_question(choice, keep.get(), app)
        })
    };
    AlertDialogWithCallbacks::for_app(
        crate::t!("zap-import-sync-title"),
        crate::t!("zap-import-offer-sync-body"),
        vec![
            answer(crate::t!("zap-import-offer-sync-copy"), SyncChoice::Copy),
            answer(
                crate::t!("zap-import-offer-sync-rename"),
                SyncChoice::Rename,
            ),
            answer(crate::t!("zap-import-offer-sync-leave"), SyncChoice::Leave),
            // Nothing is noted: the question comes again on the next start.
            ModalButton::for_app(crate::t!("zap-import-offer-later"), |_| {}),
        ],
        {
            let keep = keep.clone();
            move |_| keep.set(true)
        },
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
    use diesel::Connection as _;
    use diesel::connection::SimpleConnection as _;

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

/// On the start after an import, tells how to remove what Zap left. Otherwise, while no Zap
/// install was imported, asks whether to import the one found; and after an import, asks
/// whether to import Zap's settings again once they were modified after the import. The
/// plugin's settings turn either question off. Looking at Zap's files happens in the
/// background; the question appears in the window that was opened first.
pub fn offer_zap_import(ctx: &mut ViewContext<Workspace>) {
    if OFFERED_THIS_RUN.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Some((errors, command)) = take_removal_pending() {
        ctx.spawn(async {}, move |workspace, (), ctx| {
            // The only word of how to remove what Zap left: it has no "Don't show again" box.
            workspace
                .show_native_modal_without_dont_show_again(removal_dialog(errors, command), ctx);
        });
        return;
    }
    match imported_at() {
        Some(imported) => {
            if super::setting_enabled(PLUGIN_ID, ASK_TO_UPDATE) {
                offer_settings_update(imported, ctx);
            }
        }
        None => {
            if super::setting_enabled(PLUGIN_ID, ASK_TO_IMPORT) {
                look_and_offer(false, ctx);
            }
        }
    }
}

/// Asks whether to import Zap's settings again, when they were modified after the import at
/// `imported`.
fn offer_settings_update(imported: u64, ctx: &mut ViewContext<Workspace>) {
    ctx.spawn(
        async { settings_modified() },
        move |workspace, modified, ctx| {
            if !settings_changed(imported, modified) {
                return;
            }
            let dialog = AlertDialogWithCallbacks::for_app(
                crate::t!("zap-import-update-title"),
                crate::t!("zap-import-update-body"),
                vec![
                    ModalButton::for_app(crate::t!("zap-import-update-accept"), |app| {
                        start_settings_update(app)
                    }),
                    // Zap's settings as they are now are not offered again; a later change is.
                    ModalButton::for_app(crate::t!("zap-import-update-skip"), |_| mark_imported()),
                    // The last button is the one Escape presses: nothing is noted, so the
                    // question comes again on the next start.
                    ModalButton::for_app(crate::t!("zap-import-offer-later"), |_| {}),
                ],
                // The dialog's "Don't show again" box turns the question off.
                |app| stop_asking(ASK_TO_UPDATE, app),
            );
            workspace.show_native_modal(dialog, ctx);
        },
    );
}

/// Offers the import because the user asked for it in the plugin settings, also when the
/// question at startup is turned off or Zap was imported before, and says so when there is no
/// Zap install to import.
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
                Some(_) | None => None,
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
                    // The only answer to the user's request: no "Don't show again" box.
                    workspace.show_native_modal_without_dont_show_again(dialog, ctx);
                }
                return;
            };
            let kept = {
                use warpui::SingletonEntity as _;
                kept_sync_choice(*ZapImportSettings::as_ref(ctx).synced_gist)
            };
            let accept = if let (true, Some(choice)) = (has_sync, kept) {
                // What to do with Zap's sync was answered for good.
                ModalButton::for_app(crate::t!("zap-import-offer-accept"), move |app| {
                    start_import(choice, app)
                })
            } else if has_sync {
                ModalButton::for_app(crate::t!("zap-import-offer-continue"), |_| {
                    NEXT_DIALOG.with(|next| *next.borrow_mut() = Some(sync_dialog()));
                })
            } else {
                ModalButton::for_app(crate::t!("zap-import-offer-accept"), |app| {
                    start_import(SyncChoice::NoSync, app)
                })
            };
            // The last button is the one Escape presses: nothing is noted, so the question
            // comes again on the next start.
            let later = if on_request {
                crate::t!("common-cancel")
            } else {
                crate::t!("zap-import-offer-later")
            };
            let dialog = AlertDialogWithCallbacks::for_app(
                crate::t!("zap-import-offer-title"),
                crate::t!("zap-import-offer-body"),
                vec![accept, ModalButton::for_app(later, |_| {})],
                // The dialog's "Don't show again" box turns the question at startup off.
                |app| stop_asking(ASK_TO_IMPORT, app),
            );
            workspace.show_native_modal(dialog, ctx);
        },
    );
}

#[cfg(test)]
#[path = "zap_import_tests.rs"]
mod tests;
