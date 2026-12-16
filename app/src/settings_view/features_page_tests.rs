// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: the note's text comes from the translations and names ZapNG.

use super::native_shell_completions_description;

#[test]
fn native_shell_completions_note_says_the_shell_answers_only_when_warp_has_none() {
    crate::i18n::init(Some("en"));
    assert_eq!(
        native_shell_completions_description(true, true, true, "Tab").as_deref(),
        Some("When ZapNG has no completions for a command, press Tab to ask your shell.")
    );
}

#[test]
fn native_shell_completions_note_is_shown_only_with_all_three_settings_and_a_keybinding() {
    assert_eq!(
        native_shell_completions_description(true, true, true, ""),
        None
    );
    assert_eq!(
        native_shell_completions_description(false, true, true, "Tab"),
        None
    );
    assert_eq!(
        native_shell_completions_description(true, false, true, "Tab"),
        None
    );
    assert_eq!(
        native_shell_completions_description(true, true, false, "Tab"),
        None
    );
}
