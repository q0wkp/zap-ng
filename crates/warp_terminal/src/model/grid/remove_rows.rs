// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Taking rows out of the middle of a grid.

use std::ops::Range;

use super::GridHandler;
use crate::model::VisibleRow;
use crate::model::grid::Dimensions as _;
use crate::model::grid::cell::{DEFAULT_CHAR, Flags};
use crate::model::grid::row::Row;

impl GridHandler {
    /// The text of every row down to the cursor's, each without what is blank at its end.
    pub fn row_texts_to_cursor(&self) -> Vec<String> {
        let mut texts: Vec<String> = self
            .flat_storage
            .rows_from(0)
            .map(|row| row_text(&row))
            .collect();
        texts.extend(
            (0..=self.grid.cursor.point.row.0).map(|row| row_text(&self.grid[VisibleRow(row)])),
        );
        texts
    }

    /// Removes the rows in `ranges`, which are in order and apart. What is below them moves up,
    /// the cursor with it; a cursor in a removed row comes to stand at the start of the row that
    /// takes its place.
    pub fn remove_rows(&mut self, ranges: &[Range<usize>]) {
        let Some(first) = ranges.first().map(|range| range.start) else {
            return;
        };
        let visible_rows = self.visible_rows();
        let columns = self.columns();
        let history = self.history_size();
        let cursor_row = self.rows_to_cursor();
        let is_removed = |row: usize| ranges.iter().any(|range| range.contains(&row));

        // Everything from the first removed row on goes through the scrollback, as in a resize.
        let taken_from = first.min(history);
        let mut rows = self.flat_storage.pop_rows(history - taken_from);
        rows.extend((0..visible_rows).map(|row| self.grid[VisibleRow(row)].clone()));
        let kept: Vec<Row> = rows
            .into_iter()
            .enumerate()
            .filter(|(index, _)| !is_removed(taken_from + index))
            .map(|(_, row)| row)
            .collect();
        self.flat_storage.push_rows_without_truncation(&kept);
        let rows = self.flat_storage.pop_rows(visible_rows);
        self.grid.set_stored_rows(rows, visible_rows, columns);

        let removed_above = (first..cursor_row).filter(|row| is_removed(*row)).count();
        let row = VisibleRow((cursor_row - removed_above).saturating_sub(self.history_size()));
        let cursor = &mut self.grid.cursor;
        cursor.point.row = row;
        if is_removed(cursor_row) {
            cursor.point.col = 0;
            cursor.input_needs_wrap = false;
        }
        self.grid.saved_cursor.point = self.grid.cursor.point;
        self.grid.max_cursor_point = self.grid.cursor.point;

        if !self.secrets.is_empty() {
            self.scan_for_secrets_after_resize();
        }
        self.refilter_lines();
    }
}

fn row_text(row: &Row) -> String {
    let mut text: String = row[..]
        .iter()
        .filter(|cell| {
            !cell
                .flags()
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        })
        .map(|cell| if cell.c == DEFAULT_CHAR { ' ' } else { cell.c })
        .collect();
    text.truncate(text.trim_end().len());
    text
}

#[cfg(test)]
#[path = "remove_rows_tests.rs"]
mod tests;
