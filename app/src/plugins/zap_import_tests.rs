// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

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
fn zaps_settings_are_offered_again_only_once_they_changed() {
    let imported = ".zap/settings.toml 0000000000000001\n";
    assert!(!settings_changed(imported, imported));
    assert!(settings_changed(
        imported,
        ".zap/settings.toml 0000000000000002\n"
    ));
    // An import that found no settings file, and one appearing later.
    assert!(settings_changed("", imported));
    // Zap's settings are gone: nothing to import.
    assert!(!settings_changed(imported, ""));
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
