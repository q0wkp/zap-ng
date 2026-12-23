// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: the note's text comes from the translations and names ZapNG.

use warpui::App;

use super::*;
use crate::workspace::view::tests::{initialize_app, mock_workspace};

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

fn assert_tab_behavior(
    app: &App,
    features_page: &ViewHandle<FeaturesPageView>,
    expected: TabBehavior,
) {
    features_page.read(app, |features_page, ctx| {
        assert_eq!(*features_page.tab_behavior, expected);
        let selected_action = features_page
            .tab_behavior_dropdown
            .as_ref(ctx)
            .selected_action();
        assert!(
            matches!(
                selected_action,
                Some(FeaturesPageAction::SetTabBehavior(selected)) if selected == expected
            ),
            "expected the tab behavior dropdown to select {expected:?}"
        );
    });
}

#[test]
fn tab_behavior_dropdown_follows_keybinding_changes_made_outside_the_page() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        // Register the editable bindings the tab behavior is derived from.
        app.update(crate::terminal::input::init);
        app.update(crate::editor::init);
        let workspace = mock_workspace(&mut app);
        let global_resource_handles = GlobalResourceHandles::mock(&mut app);
        let features_page = workspace.update(&mut app, |_, ctx| {
            ctx.add_typed_action_view(|ctx| FeaturesPageView::new(global_resource_handles, ctx))
        });
        assert_tab_behavior(&app, &features_page, TabBehavior::Completions);

        // Rebind the keys the way the keybindings page does, without selecting the page again.
        app.update(|ctx| {
            set_custom_keybinding(OPEN_COMPLETIONS_KEYBINDING_NAME, &CTRL_SPACE_KEYSTROKE, ctx);
        });
        assert_tab_behavior(&app, &features_page, TabBehavior::UserDefined);

        app.update(|ctx| {
            set_custom_keybinding(ACCEPT_AUTOSUGGESTION_KEYBINDING_NAME, &TAB_KEYSTROKE, ctx);
        });
        assert_tab_behavior(&app, &features_page, TabBehavior::Autosuggestions);

        app.update(|ctx| {
            reset_keybinding_to_default(ACCEPT_AUTOSUGGESTION_KEYBINDING_NAME, ctx);
            reset_keybinding_to_default(OPEN_COMPLETIONS_KEYBINDING_NAME, ctx);
        });
        assert_tab_behavior(&app, &features_page, TabBehavior::Completions);
    });
}
