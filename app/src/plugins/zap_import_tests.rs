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
