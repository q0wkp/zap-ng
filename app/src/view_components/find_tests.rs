// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use zap_ng_core::ui::appearance::Appearance;
use zap_ng_ui::platform::WindowStyle;
use zap_ng_ui::App;

use super::{Find, FindDirection, FindEvent, FindModel};
use crate::auth::AuthStateProvider;
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::test_util::settings::initialize_settings_for_tests;
use crate::vim_registers::VimRegisters;
use crate::workspace::sync_inputs::SyncedInputState;
use crate::workspaces::user_workspaces::UserWorkspaces;

struct MockFindModel;

impl zap_ng_ui::Entity for MockFindModel {
    type Event = FindEvent;
}

impl FindModel for MockFindModel {
    fn focused_match_index(&self) -> Option<usize> {
        None
    }
    fn match_count(&self) -> usize {
        0
    }
    fn default_find_direction(&self, _app: &zap_ng_ui::AppContext) -> FindDirection {
        FindDirection::Down
    }
}

fn initialize_test_app(app: &mut App) {
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());
    app.add_singleton_model(|_| Appearance::mock());
    app.add_singleton_model(|_| SyncedInputState::mock());
    app.add_singleton_model(|_| VimRegisters::new());
    app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
    app.add_singleton_model(|ctx| UserWorkspaces::mock(vec![], ctx));
}

#[test]
fn test_set_query_text_replaces_existing_text() {
    App::test((), |mut app| async move {
        initialize_test_app(&mut app);

        let model = app.add_model(|_| MockFindModel);
        let (_, find_view) =
            app.add_window(WindowStyle::NotStealFocus, |ctx| Find::new(model, ctx));

        find_view.update(&mut app, |view, ctx| {
            view.set_query_text("first", ctx);
        });
        let text = find_view.read(&app, |view, ctx| view.editor_text(ctx));
        assert_eq!(text, "first");

        find_view.update(&mut app, |view, ctx| {
            view.set_query_text("second", ctx);
        });
        let text = find_view.read(&app, |view, ctx| view.editor_text(ctx));
        assert_eq!(text, "second");
    })
}
