// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::GridHandler;
use crate::model::Point;
use crate::model::ansi::Processor;
use crate::model::grid::Dimensions as _;

/// A grid of four rows and ten columns that shows `output`.
fn grid(output: &str) -> GridHandler {
    let mut grid = GridHandler::new_for_test_with_scroll_limit(4, 10, 100);
    Processor::new().parse_bytes(grid.ansi_handler(), output.as_bytes(), &mut std::io::sink());
    grid
}

#[test]
fn rows_are_removed_from_the_screen_and_the_scrollback() {
    let mut grid = grid("one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix\r\nseven\r\n");
    assert_eq!(
        grid.row_texts_to_cursor(),
        ["one", "two", "three", "four", "five", "six", "seven", ""]
    );

    grid.remove_rows(&[1..3, 4..6]);
    assert_eq!(grid.row_texts_to_cursor(), ["one", "four", "seven", ""]);
    assert_eq!(grid.cursor_point(), Point::new(3, 0));
    assert_eq!(grid.visible_rows(), 4);
}

#[test]
fn a_grid_left_with_fewer_rows_than_the_screen_starts_at_its_top() {
    let mut grid = grid("one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
    let but_the_last = 0..5;
    grid.remove_rows(&[but_the_last]);
    assert_eq!(grid.row_texts_to_cursor(), ["six"]);
    assert_eq!(grid.cursor_point(), Point::new(0, 3));
    assert_eq!(grid.history_size(), 0);

    let the_last = 0..1;
    grid.remove_rows(&[the_last]);
    assert_eq!(grid.row_texts_to_cursor(), [""]);
    assert_eq!(grid.cursor_point(), Point::new(0, 0));
}

#[test]
fn what_is_printed_after_a_removal_follows_what_was_kept() {
    let mut grid = grid("one\r\ntwo\r\nthree\r\n");
    let but_the_first = 1..3;
    grid.remove_rows(&[but_the_first]);
    Processor::new().parse_bytes(grid.ansi_handler(), b"four", &mut std::io::sink());
    assert_eq!(grid.row_texts_to_cursor(), ["one", "four"]);
}
