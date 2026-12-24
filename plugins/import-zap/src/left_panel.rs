// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Migration 3: the tab the left panel of a window showed, which Zap stored in the database as
//! `ZapDrive` and ZapNG reads as `WarpDrive`. It comes with an imported install.

use serde_json::Value;

use crate::migrations::{Change, Work};

const TABLE: &str = "panels";
const COLUMN: &str = "left_panel";
const ZAP_TAB: &str = r#""left_panel_displayed_tab":"ZapDrive""#;
const TAB: &str = r#""left_panel_displayed_tab":"WarpDrive""#;

pub fn rename_zap_tab(work: &mut Work) -> Result<(), String> {
    let changes: Vec<Change> = work
        .rows(TABLE)
        .iter()
        .filter_map(|row| {
            let panel = row.get(COLUMN)?.as_str()?;
            panel.contains(ZAP_TAB).then(|| Change {
                table: TABLE,
                rowid: row.get("rowid").and_then(Value::as_i64).unwrap_or_default(),
                column: COLUMN,
                from: panel.into(),
                to: panel.replace(ZAP_TAB, TAB).into(),
            })
        })
        .collect();
    work.changes.extend(changes);
    Ok(())
}

#[cfg(test)]
#[path = "left_panel_tests.rs"]
mod tests;
