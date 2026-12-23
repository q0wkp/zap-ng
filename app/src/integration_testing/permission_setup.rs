// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps that open and close the permission setup, for the test that takes its pictures.

use std::time::Duration;

use warpui::integration::TestStep;
use warpui::{App, WindowId, async_assert};

use crate::integration_testing::view_getters::workspace_view;
use crate::permission_setup::PermissionSetupView;
use crate::workspace::WorkspaceAction;

/// How long the dialog is given to read the permissions and draw their states.
const SETTLE: Duration = Duration::from_secs(3);

fn is_open(app: &App, window_id: WindowId) -> bool {
    app.views_of_type::<PermissionSetupView>(window_id)
        .and_then(|views| views.into_iter().next())
        .is_some_and(|view| view.read(app, |view, _| view.is_open()))
}

/// Opens the permission setup as the command palette and the Privacy page do.
pub fn open_permission_setup() -> TestStep {
    TestStep::new("Open the permission setup")
        .with_action(|app, window_id, _| {
            let workspace = workspace_view(app, window_id);
            app.dispatch_typed_action(
                window_id,
                &[workspace.id()],
                &WorkspaceAction::OpenPermissionSetup,
            );
        })
        .add_named_assertion("the permission setup is open", |app, window_id| {
            async_assert!(
                is_open(app, window_id),
                "Expected the permission setup to be open"
            )
        })
        .set_post_step_pause(SETTLE)
}

/// Closes the permission setup with the key its Done button is bound to.
pub fn close_permission_setup() -> TestStep {
    TestStep::new("Close the permission setup")
        .with_keystrokes(&["escape"])
        .add_named_assertion("the permission setup is closed", |app, window_id| {
            async_assert!(
                !is_open(app, window_id),
                "Expected the permission setup to be closed"
            )
        })
        .set_post_step_pause(Duration::from_millis(500))
}
