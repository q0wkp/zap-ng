// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: registered the alias preview setting; renamed the Warp and Zap names to ZapNG.

#[cfg(test)]
use warpui::App;

#[cfg(test)]
pub fn initialize_settings_for_tests(app: &mut App) {
    use warp_core::execution_mode::ExecutionMode;
    initialize_settings_for_tests_with_mode(app, ExecutionMode::App, false);
}

#[cfg(test)]
pub fn initialize_settings_for_tests_with_mode(
    app: &mut App,
    mode: warp_core::execution_mode::ExecutionMode,
    is_sandboxed: bool,
) {
    use warp_core::execution_mode::ExecutionMode;

    let is_headless = match mode {
        ExecutionMode::App => false,
        ExecutionMode::Sdk => true,
    };
    initialize_settings_for_tests_with_mode_and_headlessness(app, mode, is_sandboxed, is_headless);
}

#[cfg(test)]
pub fn initialize_settings_for_tests_with_mode_and_headlessness(
    app: &mut App,
    mode: warp_core::execution_mode::ExecutionMode,
    is_sandboxed: bool,
    is_headless: bool,
) {
    use settings::manager::SettingsManager;
    use warp_core::execution_mode::AppExecutionMode;
    use warp_core::semantic_selection::SemanticSelection;

    use crate::drive::settings::WarpDriveSettings;
    use crate::search::command_search::settings::CommandSearchSettings;
    use crate::settings::app_icon::AppIconSettings;
    use crate::settings::{
        AISettings, AccessibilitySettings, AliasExpansionSettings, AliasPreviewSettings,
        AppEditorSettings, BlockVisibilitySettings, CloudPreferencesSettings, CodeSettings,
        DebugSettings, EmacsBindingsSettings, FontSettings, GPUSettings, InputModeSettings,
        InputSettings, LocalControlSettings, NativePreferenceSettings, PaneSettings,
        SameLinePromptBlockSettings, ScrollSettings, SelectionSettings, SshSettings, ThemeSettings,
        VimBannerSettings, init_and_register_user_preferences,
    };
    use crate::terminal::BlockListSettings;
    use crate::terminal::general_settings::GeneralSettings;
    use crate::terminal::keys_settings::KeysSettings;
    use crate::terminal::ligature_settings::LigatureSettings;
    use crate::terminal::safe_mode_settings::SafeModeSettings;
    use crate::terminal::session_settings::SessionSettings;
    use crate::terminal::settings::TerminalSettings;
    use crate::terminal::shared_session::settings::SharedSessionSettings;
    use crate::terminal::warpify::settings::WarpifySettings;
    use crate::undo_close::UndoCloseSettings;
    use crate::user_config::WarpConfig;
    use crate::window_settings::WindowSettings;
    use crate::workspace::tab_settings::TabSettings;
    app.add_singleton_model(|ctx| {
        AppExecutionMode::new_with_headlessness(mode, is_sandboxed, is_headless, ctx)
    });

    app.update(init_and_register_user_preferences);
    app.add_singleton_model(|_ctx| SettingsManager::default());
    app.add_singleton_model(WarpConfig::mock);
    app.update(|ctx| {
        // Register a no-op secure storage provider for testing.
        warpui_extras::secure_storage::register_noop("test", ctx);
    });

    // The labels the tests compare are the English ones: without this, `t!` returns the message key.
    crate::i18n::init(Some("en"));
    crate::settings::language::LanguageSettings::register(app);
    crate::settings::zap_import::ZapImportSettings::register(app);
    crate::settings::network::NetworkSettings::register(app);
    crate::settings::CloudSyncSettings::register(app);
    crate::settings::AutoupdateSettings::register(app);
    // The cloud sync page reads the gist sync's records as soon as it is built, and that panics without a
    // path. An empty file will do: a read finds no table and logs it. Only the first path set in a process counts.
    zap_ng_ssh_manager::set_database_path(std::env::temp_dir().join(format!(
        "zap_ng_ssh_manager_test_{}.sqlite",
        std::process::id()
    )));

    AccessibilitySettings::register(app);
    app.update(AISettings::register_and_subscribe_to_events);
    // Agent selection state is read by the agent input, footer, and banner; register it with the
    // settings so every test app that has AI settings also has it.
    app.add_singleton_model(|_| crate::ai::agent_harness::AgentHarnessModel::new());
    AliasExpansionSettings::register(app);
    AliasPreviewSettings::register(app);
    // ZapNG Wave 7-3:`AmbientAgentSettings` 随 ambient-agent UI 子系统物理删。
    AppEditorSettings::register(app);
    BlockVisibilitySettings::register(app);
    BlockListSettings::register(app);
    CloudPreferencesSettings::register(app);
    CommandSearchSettings::register(app);
    DebugSettings::register(app);
    AppIconSettings::register(app);
    EmacsBindingsSettings::register(app);

    #[cfg(feature = "local_fs")]
    {
        crate::util::file::external_editor::EditorSettings::register(app);
    }

    FontSettings::register(app);
    GeneralSettings::register(app);
    GPUSettings::register(app);
    InputModeSettings::register(app);
    InputSettings::register(app);
    KeysSettings::register(app);
    LigatureSettings::register(app);
    if warp_features::FeatureFlag::WarpControlCli.is_enabled() {
        LocalControlSettings::register(app);
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        use crate::settings::LinuxAppConfiguration;
        LinuxAppConfiguration::register(app);
    }

    NativePreferenceSettings::register(app);
    SafeModeSettings::register(app);
    SameLinePromptBlockSettings::register(app);
    ScrollSettings::register(app);
    SelectionSettings::register(app);
    app.update(|ctx| {
        WarpifySettings::register(ctx);
    });
    SessionSettings::register(app);
    SshSettings::register(app);
    TabSettings::register(app);
    TerminalSettings::register(app);
    PaneSettings::register(app);
    ThemeSettings::register(app);
    UndoCloseSettings::register(app);
    VimBannerSettings::register(app);
    WarpDriveSettings::register(app);
    WindowSettings::register(app);
    SharedSessionSettings::register(app);
    CodeSettings::register(app);
    SemanticSelection::register(app);

    app.update(|ctx| {
        // Add settings models that are backed by secure storage, not user preferences.
        ctx.add_singleton_model(ai::api_keys::ApiKeyManager::new);
    });
}
