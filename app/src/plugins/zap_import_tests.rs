// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

#![allow(clippy::redundant_field_names)]

use diesel::connection::SimpleConnection as _;
use diesel::{Connection as _, QueryableByName, RunQueryDsl as _};

use super::*;

#[derive(QueryableByName)]
struct Panel {
    #[diesel(sql_type = diesel::sql_types::Text)]
    left_panel: String,
}

#[test]
fn renames_the_left_panel_tab_zap_stored() {
    let mut conn = diesel::sqlite::SqliteConnection::establish(":memory:").unwrap();
    conn.batch_execute(
        r#"CREATE TABLE panels (id INTEGER PRIMARY KEY, tab_id INTEGER, left_panel TEXT, right_panel TEXT);
        INSERT INTO panels (tab_id, left_panel) VALUES
            (1, '{"left_panel_displayed_tab":"ZapDrive","pane_group_id":"ZapDrive","width":300}'),
            (2, '{"left_panel_displayed_tab":"FileTree","pane_group_id":"a","width":300}');"#,
    )
    .unwrap();
    conn.batch_execute(RENAME_DATABASE_VALUES).unwrap();
    let panels: Vec<Panel> = diesel::sql_query("SELECT left_panel FROM panels ORDER BY tab_id")
        .load(&mut conn)
        .unwrap();
    let first: crate::app_state::LeftPanelSnapshot =
        serde_json::from_str(&panels[0].left_panel).unwrap();
    assert_eq!(
        first.left_panel_displayed_tab,
        crate::app_state::LeftPanelDisplayedTab::WarpDrive
    );
    assert!(panels[1].left_panel.contains("FileTree"));
}

#[test]
fn removal_command_quotes_each_directory() {
    assert_eq!(
        removal_command(&[".zap", "Library/Application Support/dev.zap.Zap"]),
        r#"rm -rf -- "$HOME/.zap" "$HOME/Library/Application Support/dev.zap.Zap""#
    );
}

#[test]
fn zaps_settings_are_offered_again_only_once_modified_after_the_import() {
    assert!(settings_changed(1_000, Some(1_001)));
    assert!(!settings_changed(1_000, Some(1_000)));
    assert!(!settings_changed(1_000, Some(999)));
    // Zap has no settings file: nothing to import.
    assert!(!settings_changed(1_000, None));
}

#[test]
fn an_import_of_the_settings_alone_is_told_from_a_full_one() {
    assert!(is_settings_update(
        r#"{"only_settings":true,"settings_routes":[]}"#
    ));
    assert!(!is_settings_update(
        r#"{"settings_routes":[],"skip_secrets":[]}"#
    ));
    assert!(!is_settings_update("not json"));
}

#[test]
fn an_answer_about_zaps_sync_is_kept_and_read_back_as_given() {
    for choice in [SyncChoice::Copy, SyncChoice::Rename, SyncChoice::Leave] {
        assert_eq!(kept_sync_choice(sync_choice_to_keep(choice)), Some(choice));
    }
}

#[test]
fn nothing_is_kept_about_zaps_sync_until_an_answer_is() {
    assert_eq!(kept_sync_choice(ZapImportSyncedGist::default()), None);
    // Zap had no sync: there was no question to answer.
    assert_eq!(
        sync_choice_to_keep(SyncChoice::NoSync),
        ZapImportSyncedGist::Ask
    );
}

#[test]
fn the_question_about_zaps_sync_ends_with_the_button_that_answers_nothing() {
    let dialog = sync_dialog();
    // Three answers, then "Later": the last button is the one that keeps no answer.
    assert_eq!(dialog.button_data.len(), 4);
    assert_eq!(
        dialog.button_data[3].title,
        crate::t!("zap-import-offer-later")
    );
}
