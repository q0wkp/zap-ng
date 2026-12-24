// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the import of a Zap install remembers of the user's answers.

use ::settings::macros::define_settings_group;
use ::settings::{SupportedPlatforms, SyncToCloud};
use serde::{Deserialize, Serialize};

/// What becomes of the gist Zap synced to when a Zap install is imported.
#[derive(
    Default,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    settings_value::SettingsValue,
)]
#[schemars(
    description = "What becomes of the gist Zap synced to when a Zap install is imported.",
    rename_all = "snake_case"
)]
pub enum ZapImportSyncedGist {
    #[default]
    #[schemars(description = "Ask at every import.")]
    Ask,
    #[schemars(description = "Make a gist of ZapNG's own from Zap's.")]
    Copy,
    #[schemars(description = "Rename Zap's gist to ZapNG's.")]
    Rename,
    #[schemars(description = "Import without the sync.")]
    Leave,
}

define_settings_group!(ZapImportSettings, settings: [
    // The answer to "What about Zap's cloud sync?", kept when its "Don't show again" box was
    // ticked: the next import does the same without asking.
    synced_gist: ZapImportSyncedGistSetting {
        type: ZapImportSyncedGist,
        default: ZapImportSyncedGist::Ask,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: false,
        toml_path: "zap_import.synced_gist",
        description: "What becomes of the gist Zap synced to when a Zap install is imported: ask, copy it, rename it, or import without the sync.",
    },
]);
