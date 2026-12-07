// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use settings::macros::define_settings_group;
use settings::{RespectUserSyncSetting, Setting as _, SupportedPlatforms, SyncToCloud};
use warpui::{AppContext, SingletonEntity as _};

use crate::settings::AliasExpansionSettings;

define_settings_group!(AliasPreviewSettings, settings: [
    show_alias_preview: ShowAliasPreview {
        type: bool,
        default: true,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Globally(RespectUserSyncSetting::Yes),
        surface: settings::SettingSurfaces::GUI,
        private: false,
        toml_path: "terminal.input.show_alias_preview",
        description: "Whether a command that starts with an alias is shown with its expansion in a line of its own under it (`ll` over `= ls -alF`), while it is typed and in its block, leaving the command itself as typed. Has no effect while aliases are expanded as you type (terminal.input.alias_expansion_enabled), which replaces the alias in the input.",
    },
]);

/// How a command that starts with an alias is shown: the choice the settings page offers, made
/// of Warp's setting (expand as you type) and ZapNG's (show the expansion under the command).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AliasDisplayMode {
    /// The command is shown as typed, nothing more.
    AsTyped,
    /// The command is shown as typed, with its expansion in a line under it.
    Preview,
    /// The alias is replaced by its value as it is typed (Warp's alias expansion).
    ExpandAsTyped,
}

impl AliasDisplayMode {
    pub const ALL: [Self; 3] = [Self::AsTyped, Self::Preview, Self::ExpandAsTyped];

    /// The mode the two settings make up; expanding as typed wins, since it leaves no alias to
    /// preview.
    pub fn current(app: &AppContext) -> Self {
        if *AliasExpansionSettings::as_ref(app)
            .alias_expansion_enabled
            .value()
        {
            Self::ExpandAsTyped
        } else if *AliasPreviewSettings::as_ref(app).show_alias_preview.value() {
            Self::Preview
        } else {
            Self::AsTyped
        }
    }

    /// Whether Warp's expansion as you type is on in this mode.
    pub fn expands_as_typed(self) -> bool {
        self == Self::ExpandAsTyped
    }

    /// Whether ZapNG's preview setting is on in this mode. Expanding as typed keeps the preview
    /// on, so that turning the expansion off brings the preview back.
    pub fn shows_preview(self) -> bool {
        self != Self::AsTyped
    }

    pub fn dropdown_item_label(self) -> String {
        match self {
            Self::AsTyped => crate::t!("settings-features-alias-display-as-typed"),
            Self::Preview => crate::t!("settings-features-alias-display-preview"),
            Self::ExpandAsTyped => crate::t!("settings-features-alias-display-expand"),
        }
    }
}
