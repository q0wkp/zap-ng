// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Opening and closing the permission setup from the workspace.

use warpui::ViewContext;

use super::Workspace;
use crate::permission_setup::{PermissionSetupEvent, take_first_launch_opening};

impl Workspace {
    /// Shows the permission setup over this window.
    pub(super) fn open_permission_setup(&mut self, ctx: &mut ViewContext<Self>) {
        if !crate::permission_setup::is_supported() {
            return;
        }
        self.current_workspace_state.is_permission_setup_open = true;
        self.permission_setup
            .update(ctx, |view, ctx| view.open(ctx));
        ctx.focus(&self.permission_setup);
        ctx.notify();
    }

    /// Shows the permission setup in the first window of a launch, until it has been closed
    /// once.
    pub(super) fn open_permission_setup_at_first_launch(&mut self, ctx: &mut ViewContext<Self>) {
        if take_first_launch_opening(ctx) {
            self.open_permission_setup(ctx);
        }
    }

    /// The permission setup is closed: gives the focus back to the terminal.
    pub(super) fn handle_permission_setup_event(
        &mut self,
        event: &PermissionSetupEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        match event {
            PermissionSetupEvent::Closed => {
                self.current_workspace_state.is_permission_setup_open = false;
                self.focus_active_tab(ctx);
                ctx.notify();
            }
        }
    }
}
