// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn the_cancel_button_keeps_no_dont_show_again() {
    // Confirm and Cancel: only Confirm keeps the box.
    assert!(button_keeps_dont_show_again(0, 2));
    assert!(!button_keeps_dont_show_again(1, 2));
    // Three answers and Cancel.
    assert!(button_keeps_dont_show_again(2, 4));
    assert!(!button_keeps_dont_show_again(3, 4));
}

#[test]
fn the_only_button_of_a_dialog_keeps_dont_show_again() {
    assert!(button_keeps_dont_show_again(0, 1));
}
