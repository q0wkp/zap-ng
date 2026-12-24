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

#[test]
fn a_dialog_has_a_checkbox_label_of_its_own_only_when_given_one() {
    let dialog = || AlertDialogWithCallbacks::for_app("Title", "Body", vec![], |_| {});
    assert_eq!(dialog().dont_show_again_label, None);
    assert_eq!(
        dialog()
            .with_dont_show_again_label("Don't ask again.")
            .dont_show_again_label
            .as_deref(),
        Some("Don't ask again.")
    );
}
