// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The Privacy page's way back to the permission setup, on macOS.

use warp_core::ui::appearance::Appearance;
use warpui::AppContext;
use warpui::elements::{Element, MouseStateHandle};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::UiComponent;

use crate::settings_view::PrivacyPageAction;
use crate::settings_view::privacy_page::PrivacyPageView;
use crate::settings_view::settings_page::{
    LocalOnlyIconState, SettingsWidget, ToggleState, render_body_item,
};
use crate::workspace::WorkspaceAction;

/// A row that opens the permission setup.
#[derive(Default)]
pub struct PermissionSetupWidget {
    button: MouseStateHandle,
}

impl SettingsWidget for PermissionSetupWidget {
    type View = PrivacyPageView;

    fn search_terms(&self) -> &str {
        "permissions full disk access local network developer tools notifications accessibility macos"
    }

    fn should_render(&self, _app: &AppContext) -> bool {
        crate::permission_setup::is_supported()
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        let button = appearance
            .ui_builder()
            .button(ButtonVariant::Secondary, self.button.clone())
            .with_text_label(crate::t!("settings-privacy-permissions-button"))
            .build()
            .on_click(|ctx, _, _| ctx.dispatch_typed_action(WorkspaceAction::OpenPermissionSetup))
            .finish();
        render_body_item::<PrivacyPageAction>(
            crate::t!("settings-privacy-permissions-label"),
            None,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            button,
            Some(crate::t!("settings-privacy-permissions-description")),
        )
    }
}
