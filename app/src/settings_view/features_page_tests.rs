use super::native_shell_completions_description;

#[test]
fn native_shell_completions_note_says_the_shell_answers_only_when_warp_has_none() {
    assert_eq!(
        native_shell_completions_description(true, true, true, "Tab").as_deref(),
        Some("When Warp has no completions for a command, press Tab to ask your shell.")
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
