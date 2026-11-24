// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use zap_ng_core::ui::appearance::Appearance;
use zap_ng_ui::platform::WindowStyle;
use zap_ng_ui::App;

use super::DrivePanel;
use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::auth::{AuthManager, AuthStateProvider};
use crate::cloud_object::model::persistence::ObjectStoreModel;
use crate::cloud_object::model::view::ObjectStoreViewModel;
use crate::cloud_object::update_manager::UpdateManager;
use crate::cloud_object::Space;
use crate::drive::index::DriveIndexSection;
use crate::network::NetworkStatus;
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::terminal::resizable_data::ResizableData;
use crate::test_util::settings::initialize_settings_for_tests;
use crate::workspaces::user_workspaces::UserWorkspaces;
use crate::{Assets, ObjectActions};

fn initialize_app(app: &mut App) {
    initialize_settings_for_tests(app);

    app.add_singleton_model(ObjectStoreModel::mock);
    app.add_singleton_model(UserWorkspaces::default_mock);
    app.add_singleton_model(|_| NetworkStatus::new());
    app.add_singleton_model(|_| Appearance::mock());
    app.add_singleton_model(|_| ResizableData::default());
    app.add_singleton_model(UpdateManager::mock);
    app.add_singleton_model(ObjectStoreViewModel::mock);
    app.add_singleton_model(|_| ObjectActions::new(Vec::new()));
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());
    app.add_singleton_model(AuthManager::new_for_test);
    app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
    app.add_singleton_model(|_| BlocklistAIHistoryModel::new_for_test());
    #[cfg(feature = "voice_input")]
    app.add_singleton_model(voice_input::VoiceInput::new);
}

#[test]
fn test_zap_ng_drive_sections_with_no_team() {
    App::test(Assets, |mut app| async move {
        initialize_app(&mut app);

        // Instead of being in the panel module and depending on DrivePanel, this test should be in the index module.
        // It happens to be here for the time being because `DriveIndex` depends on `DrivePanel` calling the `initialize_section_states` method.
        // Ideally, the constructor should handle the necessary initialization but for now this functional test asserts that the drive index is setup.
        let (_, panel) = app.add_window(WindowStyle::NotStealFocus, DrivePanel::new);

        let index = panel.read(&app, |panel, _| panel.index_view.clone());
        index.read(&app, |index, _| {
            let sections = index.sections();
            assert_eq!(sections.len(), 1);
            assert_eq!(sections[0], DriveIndexSection::Space(Space::Personal))
        });
    })
}
