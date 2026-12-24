// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use serde_json::json;

use super::*;
use crate::test_support::Home;

#[test]
fn only_the_tab_zap_named_is_renamed() {
    let zap = r#"{"left_panel_displayed_tab":"ZapDrive","pane_group_id":"ZapDrive","width":300}"#;
    let changes = Home::new()
        .run(
            3,
            &json!({"panels": [
                {"rowid": 4, "tab_id": 1, "left_panel": zap},
                {"rowid": 5, "left_panel": r#"{"left_panel_displayed_tab":"FileTree"}"#},
                {"rowid": 6, "left_panel": null},
                {"rowid": 7},
            ]}),
        )
        .unwrap();
    assert_eq!(
        changes,
        json!([{
            "table": "panels", "rowid": 4, "column": "left_panel", "from": zap,
            "to": r#"{"left_panel_displayed_tab":"WarpDrive","pane_group_id":"ZapDrive","width":300}"#
        }])
    );
}

#[test]
fn a_database_without_panels_is_left_alone() {
    assert_eq!(Home::new().run(3, &json!({})), Ok(Value::Null));
}
