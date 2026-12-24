// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: added tests that models and providers without an enabled field stay enabled, that the default CLI agent follows the default session mode, and the sync of a provider's models with its API; renamed the Warp and Zap names to ZapNG.

use chrono::Utc;
use settings::schema::SettingSchemaEntry;
use settings::{SettingSurfaces, SettingsMode};
use warpui::{App, SingletonEntity};

use super::*;
use crate::ai::request_usage_model::{RequestLimitInfo, RequestLimitRefreshDuration};
use crate::report_if_error;
use crate::server_time::ServerTimestamp;
use crate::test_util::settings::initialize_settings_for_tests;

fn create_test_request_limit_info(
    limit: usize,
    used: usize,
    next_refresh: DateTime<Utc>,
    is_unlimited: bool,
    refresh_duration: RequestLimitRefreshDuration,
) -> RequestLimitInfo {
    RequestLimitInfo {
        limit,
        num_requests_used_since_refresh: used,
        next_refresh_time: ServerTimestamp::new(next_refresh),
        is_unlimited,
        request_limit_refresh_duration: refresh_duration,
        is_unlimited_voice: false,
        voice_request_limit: 0,
        voice_requests_used_since_last_refresh: 0,
        max_files_per_repo: 5000,
        embedding_generation_batch_size: 100,
    }
}

#[test]
fn auto_approve_denylist_bypass_defaults_off_and_is_available_in_gui_settings() {
    let setting = AutoApproveBypassesCommandDenylist::new(None);
    assert!(!*setting.value());
    assert_eq!(
        AutoApproveBypassesCommandDenylist::toml_path(),
        Some("agents.warp_agent.other.auto_approve_bypasses_command_denylist")
    );

    let entry = inventory::iter::<SettingSchemaEntry>
        .into_iter()
        .find(|entry| {
            entry.hierarchy == Some("agents.warp_agent.other")
                && entry.storage_key == "auto_approve_bypasses_command_denylist"
        })
        .expect("expected auto-approve denylist bypass schema entry");
    let surfaces: SettingSurfaces = (entry.surfaces_fn)();
    assert!(surfaces.includes(SettingsMode::Gui));
}

#[test]
fn the_command_lists_are_stored_in_zap_ng_toml() {
    for (setting_path, file_path) in [
        (
            AgentCommandAllowlist::toml_path(),
            "agent.command_allow_list",
        ),
        (AgentCommandDenylist::toml_path(), "agent.command_ask_list"),
        (
            AgentCommandBlacklist::toml_path(),
            "agent.command_deny_list",
        ),
        (
            AgentCommandBlacklistAllowedInSandbox::toml_path(),
            "agent.command_deny_list_allowed_in_sandbox",
        ),
    ] {
        assert_eq!(
            crate::settings::zap_ng_file::ZAP_NG_SETTINGS
                .iter()
                .find(|(path, _)| Some(*path) == setting_path)
                .map(|(_, path)| *path),
            Some(file_path)
        );
    }
}

#[test]
fn the_allow_list_ships_empty_and_the_others_with_entries() {
    assert!(AgentCommandAllowlist::new(None).value().is_empty());
    assert_eq!(
        *AgentCommandDenylist::new(None).value(),
        *DEFAULT_COMMAND_EXECUTION_DENYLIST
    );
    assert_eq!(
        *AgentCommandBlacklist::new(None).value(),
        *crate::ai::blocklist::command_blacklist::SHIPPED_BLACKLIST
    );
    assert!(
        AgentCommandBlacklistAllowedInSandbox::new(None)
            .value()
            .is_empty()
    );
}

// FocusedTerminalInfo Tests

#[test]
fn test_update_both_values_changed() {
    App::test((), |mut app| async move {
        // Create FocusedTerminalInfo with default values (false, false)
        let model_handle = app.add_model(|_| FocusedTerminalInfo::default());

        // Setup event tracking
        let (sender, receiver) = async_channel::unbounded();
        app.update(|ctx| {
            let sender = sender.clone();
            ctx.subscribe_to_model(
                &model_handle,
                move |_, event: &FocusedTerminalInfoEvent, _| match event {
                    FocusedTerminalInfoEvent::TerminalInfoUpdated => {
                        let _ = sender.try_send(());
                    }
                },
            );
        });

        // Update both values to (true, false)
        model_handle.update(&mut app, |model, ctx| {
            model.update(true, false, ctx);
        });

        // Verify model state
        model_handle.read(&app, |model, _| {
            assert!(model.contains_any_remote_blocks());
            assert!(!model.contains_any_restored_remote_blocks());
        });

        // Verify event was emitted exactly once
        let mut count = 0;
        while receiver.try_recv().is_ok() {
            count += 1;
        }
        assert_eq!(count, 1);
    });
}

#[test]
fn test_update_additional_value_changed() {
    App::test((), |mut app| async move {
        // Create FocusedTerminalInfo with default values (false, false)
        let model_handle = app.add_model(|_| FocusedTerminalInfo::default());

        // Setup event tracking
        let (sender, receiver) = async_channel::unbounded();
        app.update(|ctx| {
            let sender = sender.clone();
            ctx.subscribe_to_model(
                &model_handle,
                move |_, event: &FocusedTerminalInfoEvent, _| match event {
                    FocusedTerminalInfoEvent::TerminalInfoUpdated => {
                        let _ = sender.try_send(());
                    }
                },
            );
        });

        // First update to (true, false)
        model_handle.update(&mut app, |model, ctx| {
            model.update(true, false, ctx);
        });

        // Clear events by draining the channel
        while receiver.try_recv().is_ok() {}

        // Now update to (true, true) - only changing restored blocks
        model_handle.update(&mut app, |model, ctx| {
            model.update(true, true, ctx);
        });

        // Verify model state
        model_handle.read(&app, |model, _| {
            assert!(model.contains_any_remote_blocks());
            assert!(model.contains_any_restored_remote_blocks());
        });

        // Verify event was emitted exactly once
        let mut count = 0;
        while receiver.try_recv().is_ok() {
            count += 1;
        }
        assert_eq!(count, 1);
    });
}

#[test]
fn test_update_no_change() {
    App::test((), |mut app| async move {
        // Create FocusedTerminalInfo with default values (false, false)
        let model_handle = app.add_model(|_| FocusedTerminalInfo::default());

        // Setup event tracking
        let (sender, receiver) = async_channel::unbounded();
        app.update(|ctx| {
            let sender = sender.clone();
            ctx.subscribe_to_model(
                &model_handle,
                move |_, event: &FocusedTerminalInfoEvent, _| match event {
                    FocusedTerminalInfoEvent::TerminalInfoUpdated => {
                        let _ = sender.try_send(());
                    }
                },
            );
        });

        // First update to (true, true)
        model_handle.update(&mut app, |model, ctx| {
            model.update(true, true, ctx);
        });

        // Clear events by draining the channel
        while receiver.try_recv().is_ok() {}

        // Update with same values (true, true)
        model_handle.update(&mut app, |model, ctx| {
            model.update(true, true, ctx);
        });

        // Verify model state remains the same
        model_handle.read(&app, |model, _| {
            assert!(model.contains_any_remote_blocks());
            assert!(model.contains_any_restored_remote_blocks());
        });

        // Verify no event was emitted
        let mut count = 0;
        while receiver.try_recv().is_ok() {
            count += 1;
        }
        assert_eq!(count, 0);
    });
}

#[test]
fn test_update_only_remote_toggles() {
    App::test((), |mut app| async move {
        // Create FocusedTerminalInfo with default values (false, false)
        let model_handle = app.add_model(|_| FocusedTerminalInfo::default());

        // Setup event tracking
        let (sender, receiver) = async_channel::unbounded();
        app.update(|ctx| {
            let sender = sender.clone();
            ctx.subscribe_to_model(
                &model_handle,
                move |_, event: &FocusedTerminalInfoEvent, _| match event {
                    FocusedTerminalInfoEvent::TerminalInfoUpdated => {
                        let _ = sender.try_send(());
                    }
                },
            );
        });

        // First update to (true, true)
        model_handle.update(&mut app, |model, ctx| {
            model.update(true, true, ctx);
        });

        // Clear events by draining the channel
        while receiver.try_recv().is_ok() {}

        // Update with (false, true) - only remote blocks changes
        model_handle.update(&mut app, |model, ctx| {
            model.update(false, true, ctx);
        });

        // Verify model state
        model_handle.read(&app, |model, _| {
            assert!(!model.contains_any_remote_blocks());
            assert!(model.contains_any_restored_remote_blocks());
        });

        // Verify event was emitted exactly once
        let mut count = 0;
        while receiver.try_recv().is_ok() {
            count += 1;
        }
        assert_eq!(count, 1);
    });
}

#[test]
fn test_update_only_restored_toggles() {
    App::test((), |mut app| async move {
        // Create FocusedTerminalInfo with default values (false, false)
        let model_handle = app.add_model(|_| FocusedTerminalInfo::default());

        // Setup event tracking
        let (sender, receiver) = async_channel::unbounded();
        app.update(|ctx| {
            let sender = sender.clone();
            ctx.subscribe_to_model(
                &model_handle,
                move |_, event: &FocusedTerminalInfoEvent, _| match event {
                    FocusedTerminalInfoEvent::TerminalInfoUpdated => {
                        let _ = sender.try_send(());
                    }
                },
            );
        });

        // First update to (true, true)
        model_handle.update(&mut app, |model, ctx| {
            model.update(true, true, ctx);
        });

        // Clear events by draining the channel
        while receiver.try_recv().is_ok() {}

        // Update with (true, false) - only restored blocks changes
        model_handle.update(&mut app, |model, ctx| {
            model.update(true, false, ctx);
        });

        // Verify model state
        model_handle.read(&app, |model, _| {
            assert!(model.contains_any_remote_blocks());
            assert!(!model.contains_any_restored_remote_blocks());
        });

        // Verify event was emitted exactly once
        let mut count = 0;
        while receiver.try_recv().is_ok() {
            count += 1;
        }
        assert_eq!(count, 1);
    });
}

// ToolbarCommandMap Tests

#[test]
fn test_toolbar_command_map_deserialize_from_map() {
    let json = serde_json::json!({
        "^claude": "Claude",
        "^gemini": "Gemini",
        "^codex": ""
    });
    let map: ToolbarCommandMap = serde_json::from_value(json).unwrap();
    assert_eq!(map.0.len(), 3);
    assert_eq!(map.0["^claude"], "Claude");
    assert_eq!(map.0["^gemini"], "Gemini");
    assert_eq!(map.0["^codex"], "");
}

#[test]
fn test_toolbar_command_map_deserialize_from_legacy_vec() {
    let json = serde_json::json!(["^claude", "^gemini", "^custom"]);
    let map: ToolbarCommandMap = serde_json::from_value(json).unwrap();
    assert_eq!(map.0.len(), 3);
    // Legacy vec format should assign empty agent values.
    for (_, agent) in map.0.iter() {
        assert_eq!(agent, "");
    }
    let keys: Vec<_> = map.0.keys().collect();
    assert_eq!(keys, vec!["^claude", "^gemini", "^custom"]);
}

#[test]
fn test_toolbar_command_map_from_file_value_map_format() {
    use settings_value::SettingsValue;

    let value = serde_json::json!({
        "^claude": "Claude",
        "^amp": "Amp"
    });
    let map = ToolbarCommandMap::from_file_value(&value).unwrap();
    assert_eq!(map.0.len(), 2);
    assert_eq!(map.0["^claude"], "Claude");
    assert_eq!(map.0["^amp"], "Amp");
}

#[test]
fn test_toolbar_command_map_from_file_value_legacy_array() {
    use settings_value::SettingsValue;

    // Patterns are intentionally non-alphabetical to verify insertion order is preserved.
    let value = serde_json::json!(["^zebra", "^alpha", "^middle"]);
    let map = ToolbarCommandMap::from_file_value(&value).unwrap();
    assert_eq!(map.0.len(), 3);
    assert_eq!(map.0["^zebra"], "");
    assert_eq!(map.0["^alpha"], "");
    assert_eq!(map.0["^middle"], "");
    let keys: Vec<_> = map.0.keys().collect();
    assert_eq!(keys, vec!["^zebra", "^alpha", "^middle"]);
}

#[test]
fn test_toolbar_command_map_from_file_value_invalid() {
    use settings_value::SettingsValue;

    let value = serde_json::json!(42);
    assert!(ToolbarCommandMap::from_file_value(&value).is_none());
}

#[test]
fn test_toolbar_command_map_roundtrip() {
    use settings_value::SettingsValue;

    let mut inner = IndexMap::new();
    inner.insert("^claude".to_string(), "Claude".to_string());
    inner.insert("^custom".to_string(), String::new());
    let original = ToolbarCommandMap::new(inner);

    let file_value = original.to_file_value();
    let restored = ToolbarCommandMap::from_file_value(&file_value).unwrap();
    assert_eq!(original, restored);
}

#[test]
fn test_default_cli_agent_follows_default_session_mode() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        let current = |app: &App| {
            app.read(|ctx| {
                let settings = AISettings::as_ref(ctx);
                (
                    settings.default_session_mode(ctx),
                    settings.default_cli_agent(ctx),
                )
            })
        };
        let set = |app: &mut App, mode, agent| {
            AISettings::handle(app).update(app, |settings, ctx| {
                settings.set_default_session_mode(mode, agent, ctx);
            });
        };

        assert_eq!(current(&app).1, None);

        set(&mut app, DefaultSessionMode::Agent, Some(CLIAgent::Codex));
        assert_eq!(
            current(&app),
            (DefaultSessionMode::Agent, Some(CLIAgent::Codex))
        );

        // The built-in agent forgets the CLI agent chosen before.
        set(&mut app, DefaultSessionMode::Agent, None);
        assert_eq!(current(&app), (DefaultSessionMode::Agent, None));

        // So does any other mode, even when given an agent.
        set(&mut app, DefaultSessionMode::Agent, Some(CLIAgent::Claude));
        set(
            &mut app,
            DefaultSessionMode::Terminal,
            Some(CLIAgent::Claude),
        );
        assert_eq!(current(&app), (DefaultSessionMode::Terminal, None));
        set(&mut app, DefaultSessionMode::Agent, None);
        assert_eq!(current(&app).1, None);

        // A stored name that isn't a known agent falls back to the built-in agent.
        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            report_if_error!(
                settings
                    .default_cli_agent
                    .set_value("NotAnAgent".to_string(), ctx)
            );
        });
        assert_eq!(current(&app), (DefaultSessionMode::Agent, None));
    });
}

#[test]
fn test_toolbar_command_map_matched_agent() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        let mut map = IndexMap::new();
        map.insert("^claude".to_string(), "Claude".to_string());
        map.insert("^gemini".to_string(), "Gemini".to_string());
        map.insert("^custom-tool".to_string(), String::new());

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            report_if_error!(
                settings
                    .cli_agent_footer_enabled_commands
                    .set_value(ToolbarCommandMap::new(map), ctx)
            );
        });

        app.read(|ctx| {
            let agent = CompiledCommandsForCodingAgentToolbar::matched_agent(ctx, "claude chat");
            assert_eq!(agent, Some(CLIAgent::Claude));

            let agent = CompiledCommandsForCodingAgentToolbar::matched_agent(ctx, "gemini ask");
            assert_eq!(agent, Some(CLIAgent::Gemini));

            let agent =
                CompiledCommandsForCodingAgentToolbar::matched_agent(ctx, "custom-tool --flag");
            assert_eq!(agent, Some(CLIAgent::Unknown));

            let agent =
                CompiledCommandsForCodingAgentToolbar::matched_agent(ctx, "unmatched-command");
            assert_eq!(agent, None);
        });
    });
}

#[test]
fn test_should_display_quota_reset_banner_with_empty_history() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // With empty history, banner should not be displayed
            assert!(!settings.should_display_quota_reset_banner());
        });
    });
}

#[test]
fn test_should_display_quota_reset_banner_with_quota_exceeded_not_dismissed() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        // Set up a history with a previous cycle that had quota exceeded and banner not dismissed
        let now = Utc::now();
        let previous_end_date = now - chrono::Duration::days(15);
        let current_end_date = now + chrono::Duration::days(15);

        let previous_cycle = CycleInfo {
            end_date: previous_end_date,
            was_quota_exceeded: true,
            banner_state: BannerState { dismissed: false },
        };

        let current_cycle = CycleInfo {
            end_date: current_end_date,
            was_quota_exceeded: false,
            banner_state: BannerState::default(),
        };

        let cycle_history = vec![previous_cycle, current_cycle];

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ai_request_quota_info
                .set_value(AIRequestQuotaInfo { cycle_history }, ctx)
                .unwrap();
        });

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // Banner should be displayed when the previous cycle had quota exceeded and banner not dismissed
            assert!(settings.should_display_quota_reset_banner());
        });
    });
}

#[test]
fn test_should_display_quota_reset_banner_with_quota_exceeded_dismissed() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        // Set up a history with a previous cycle that had quota exceeded but banner was dismissed
        let now = Utc::now();
        let previous_end_date = now - chrono::Duration::days(15);
        let current_end_date = now + chrono::Duration::days(15);

        let previous_cycle = CycleInfo {
            end_date: previous_end_date,
            was_quota_exceeded: true,
            banner_state: BannerState { dismissed: true },
        };

        let current_cycle = CycleInfo {
            end_date: current_end_date,
            was_quota_exceeded: false,
            banner_state: BannerState::default(),
        };

        let cycle_history = vec![previous_cycle, current_cycle];

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ai_request_quota_info
                .set_value(AIRequestQuotaInfo { cycle_history }, ctx)
                .unwrap();
        });

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // Banner should not be displayed when the previous cycle had quota exceeded but banner was dismissed
            assert!(!settings.should_display_quota_reset_banner());
        });
    });
}

#[test]
fn test_should_display_quota_reset_banner_with_quota_not_exceeded() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        // Set up a history with a previous cycle that did not have quota exceeded
        let now = Utc::now();
        let previous_end_date = now - chrono::Duration::days(15);
        let current_end_date = now + chrono::Duration::days(15);

        let previous_cycle = CycleInfo {
            end_date: previous_end_date,
            was_quota_exceeded: false,
            banner_state: BannerState::default(),
        };

        let current_cycle = CycleInfo {
            end_date: current_end_date,
            was_quota_exceeded: false,
            banner_state: BannerState::default(),
        };

        let cycle_history = vec![previous_cycle, current_cycle];

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ai_request_quota_info
                .set_value(AIRequestQuotaInfo { cycle_history }, ctx)
                .unwrap();
        });

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // Banner should not be displayed when the previous cycle did not have quota exceeded
            assert!(!settings.should_display_quota_reset_banner());
        });
    });
}

#[test]
fn test_should_display_quota_reset_banner_with_only_one_cycle() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        // Set up a history with only one cycle
        let now = Utc::now();
        let current_end_date = now + chrono::Duration::days(15);

        let current_cycle = CycleInfo {
            end_date: current_end_date,
            was_quota_exceeded: true, // Even if quota is exceeded
            banner_state: BannerState::default(),
        };

        let cycle_history = vec![current_cycle];

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ai_request_quota_info
                .set_value(AIRequestQuotaInfo { cycle_history }, ctx)
                .unwrap();
        });

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // Banner should not be displayed when there's only one cycle, even if quota is exceeded
            assert!(!settings.should_display_quota_reset_banner());
        });
    });
}

#[test]
fn test_update_quota_info_create_new_cycle_when_none_exists() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        let now = Utc::now();
        let next_refresh = now + chrono::Duration::days(30);

        // Create a request limit info with quota not exceeded
        let request_limit_info = create_test_request_limit_info(
            100, // limit
            50,  // used
            next_refresh,
            false, // not unlimited
            RequestLimitRefreshDuration::Monthly,
        );

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            // Ensure we start with empty history
            settings
                .ai_request_quota_info
                .set_value(
                    AIRequestQuotaInfo {
                        cycle_history: vec![],
                    },
                    ctx,
                )
                .unwrap();

            // Update quota info
            settings.update_quota_info(&request_limit_info, ctx);
        });

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // Verify a new cycle was created
            let cycle_history = &settings.ai_request_quota_info.cycle_history;
            assert_eq!(cycle_history.len(), 1);

            let cycle = &cycle_history[0];
            assert_eq!(cycle.end_date, next_refresh);
            assert!(!cycle.was_quota_exceeded);
            assert!(!cycle.banner_state.dismissed);
        });
    });
}

#[test]
fn test_update_quota_info_update_existing_cycle() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        let now = Utc::now();
        let cycle_end_date = now + chrono::Duration::days(30);

        // Set up an existing cycle
        let existing_cycle = CycleInfo {
            end_date: cycle_end_date,
            was_quota_exceeded: false,
            banner_state: BannerState::default(),
        };

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ai_request_quota_info
                .set_value(
                    AIRequestQuotaInfo {
                        cycle_history: vec![existing_cycle],
                    },
                    ctx,
                )
                .unwrap();
        });

        // Create a request limit info with updated usage
        let request_limit_info = create_test_request_limit_info(
            100, // limit
            75,  // used (increased)
            cycle_end_date,
            false, // not unlimited
            RequestLimitRefreshDuration::Monthly,
        );

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            // Update quota info
            settings.update_quota_info(&request_limit_info, ctx);
        });

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // Verify the cycle was updated
            let cycle_history = &settings.ai_request_quota_info.cycle_history;
            assert_eq!(cycle_history.len(), 1);

            let cycle = &cycle_history[0];
            assert_eq!(cycle.end_date, cycle_end_date);
            assert!(!cycle.was_quota_exceeded);
        });
    });
}

#[test]
fn test_update_quota_info_quota_exceeded() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        let now = Utc::now();
        let next_refresh = now + chrono::Duration::days(30);

        // Create a request limit info with quota exceeded
        let request_limit_info = create_test_request_limit_info(
            100, // limit
            100, // used (equal to limit, should be marked as exceeded)
            next_refresh,
            false, // not unlimited
            RequestLimitRefreshDuration::Monthly,
        );

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            // Update quota info
            settings.update_quota_info(&request_limit_info, ctx);
        });

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // Verify quota exceeded is set correctly
            let cycle_history = &settings.ai_request_quota_info.cycle_history;
            let cycle = &cycle_history[0];
            assert!(cycle.was_quota_exceeded);
        });

        // Test with unlimited requests (should never be exceeded)
        let unlimited_request_limit_info = create_test_request_limit_info(
            100, // limit
            200, // used (exceeds limit)
            next_refresh,
            true, // unlimited
            RequestLimitRefreshDuration::Monthly,
        );

        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            // Update quota info
            settings.update_quota_info(&unlimited_request_limit_info, ctx);
        });

        AISettings::handle(&app).read(&app, |settings, _ctx| {
            // Verify quota exceeded is not set for unlimited plan
            let cycle_history = &settings.ai_request_quota_info.cycle_history;
            let cycle = &cycle_history[0];
            assert!(!cycle.was_quota_exceeded);
        });
    });
}

#[test]
fn test_mark_quota_banner_as_dismissed() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        let now = Utc::now();

        // Create test cycles: two expired cycles and one future cycle
        let expired_cycle_1 = CycleInfo {
            end_date: now - chrono::Duration::days(30), // 30 days ago
            was_quota_exceeded: true,
            banner_state: BannerState { dismissed: false },
        };

        let expired_cycle_2 = CycleInfo {
            end_date: now - chrono::Duration::days(15), // 15 days ago
            was_quota_exceeded: true,
            banner_state: BannerState { dismissed: false },
        };

        let future_cycle = CycleInfo {
            end_date: now + chrono::Duration::days(15), // 15 days in future
            was_quota_exceeded: false,
            banner_state: BannerState { dismissed: false },
        };

        let cycle_history = vec![expired_cycle_1, expired_cycle_2, future_cycle];

        // Set up initial state
        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ai_request_quota_info
                .set_value(AIRequestQuotaInfo { cycle_history }, ctx)
                .unwrap();
        });

        // Mark expired cycles as dismissed
        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings.mark_quota_banner_as_dismissed(ctx);
        });

        // Verify the results
        AISettings::handle(&app).read(&app, |settings, _ctx| {
            let cycle_history = &settings.ai_request_quota_info.cycle_history;
            assert_eq!(cycle_history.len(), 3);

            // First cycle (oldest expired) should be dismissed
            assert!(cycle_history[0].banner_state.dismissed);
            // Second cycle (more recent expired) should be dismissed
            assert!(cycle_history[1].banner_state.dismissed);
            // Future cycle should not be dismissed
            assert!(!cycle_history[2].banner_state.dismissed);
        });
    });
}

#[test]
fn extra_headers_backward_compat() {
    let toml_str = r#"
        id = "test-id"
        name = "Test Provider"
        base_url = "https://api.example.com/v1"
    "#;
    let provider: AgentProvider = toml::from_str(toml_str).expect("should deserialize");
    assert!(
        provider.extra_headers.is_empty(),
        "extra_headers should default to empty vec"
    );
}

#[test]
fn extra_headers_skip_when_empty() {
    let provider = AgentProvider {
        id: "test-id".to_string(),
        name: "Test".to_string(),
        kind: AgentProviderKind::default(),
        api_type: AgentProviderApiType::default(),
        base_url: "https://api.example.com/v1".to_string(),
        models: Vec::new(),
        extra_headers: Vec::new(),
        enabled: true,
    };
    let serialized = toml::to_string(&provider).expect("should serialize");
    assert!(
        !serialized.contains("extra_headers"),
        "empty extra_headers should not appear in TOML"
    );
}

#[test]
fn extra_headers_round_trip() {
    let mut provider = AgentProvider::new_empty();
    provider.extra_headers = vec![
        ("x-portkey-provider".to_string(), "openai".to_string()),
        ("x-custom".to_string(), "value".to_string()),
    ];
    let serialized = toml::to_string(&provider).expect("should serialize");
    let deserialized: AgentProvider = toml::from_str(&serialized).expect("should deserialize");
    assert_eq!(provider.extra_headers, deserialized.extra_headers);
}

#[test]
fn provider_without_enabled_field_is_enabled() {
    let toml_str = r#"
        id = "test-id"
        name = "Test Provider"
        base_url = "https://api.example.com/v1"
    "#;
    let provider: AgentProvider = toml::from_str(toml_str).expect("should deserialize");
    assert!(provider.enabled);
}

#[test]
fn provider_enabled_field_written_only_when_disabled() {
    let mut provider = AgentProvider::new_empty();
    let serialized = toml::to_string(&provider).expect("should serialize");
    assert!(
        !serialized.contains("enabled"),
        "an enabled provider should not write the field"
    );

    provider.enabled = false;
    let serialized = toml::to_string(&provider).expect("should serialize");
    assert!(serialized.contains("enabled = false"));
    let deserialized: AgentProvider = toml::from_str(&serialized).expect("should deserialize");
    assert!(!deserialized.enabled);
}

#[test]
fn model_without_enabled_field_is_enabled() {
    let plain = r#"
        name = "Test Provider"
        base_url = "https://api.example.com/v1"
        models = ["plain-id"]
    "#;
    let full = r#"
        name = "Test Provider"
        base_url = "https://api.example.com/v1"

        [[models]]
        id = "full-entry"
    "#;
    for toml_str in [plain, full] {
        let provider: AgentProvider = toml::from_str(toml_str).expect("should deserialize");
        assert_eq!(provider.models.len(), 1);
        assert!(provider.models[0].enabled);
    }
}

#[test]
fn model_enabled_field_written_only_when_disabled() {
    let mut model = AgentProviderModel::from_id("m".to_string());
    let serialized = toml::to_string(&model).expect("should serialize");
    assert!(!serialized.contains("enabled"));

    model.enabled = false;
    let serialized = toml::to_string(&model).expect("should serialize");
    assert!(serialized.contains("enabled = false"));
    let deserialized: AgentProviderModel = toml::from_str(&serialized).expect("should deserialize");
    assert!(!deserialized.enabled);
}

#[test]
fn model_filter_matches_every_term_in_name_or_id() {
    let mut model = AgentProviderModel::from_id("anthropic/claude-sonnet-4.5".to_string());
    model.name = "Claude Sonnet 4.5".to_string();

    assert!(model.matches_filter(""));
    assert!(model.matches_filter("   "));
    assert!(model.matches_filter("SONNET"));
    assert!(model.matches_filter("anthropic sonnet"));
    assert!(model.matches_filter("claude 4.5"));
    assert!(!model.matches_filter("claude opus"));
    assert!(!model.matches_filter("gpt"));
}
#[test]
fn ai_autodetection_defaults_to_opt_in() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        AISettings::handle(&app).read(&app, |settings, ctx| {
            // NLD is opt-in: a fresh user who never touched the setting has it off.
            // This fails before the default flip (default was `true`) and passes after.
            assert!(!*settings.ai_autodetection_enabled_internal.value());
            // AI is enabled by default, so the getter reflects the opt-in setting
            // rather than a disabled-AI state.
            assert!(settings.is_any_ai_enabled(ctx));
            assert!(!settings.is_ai_autodetection_enabled(ctx));
        });
    });
}

#[test]
fn ai_autodetection_setting_can_be_toggled_on_and_off() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        // Mirrors what `/enable-natural-language-detection` does in the TUI.
        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ai_autodetection_enabled_internal
                .set_value(true, ctx)
                .unwrap();
        });
        AISettings::handle(&app).read(&app, |settings, ctx| {
            assert!(*settings.ai_autodetection_enabled_internal.value());
            assert!(settings.is_ai_autodetection_enabled(ctx));
        });

        // Mirrors what `/disable-natural-language-detection` does in the TUI.
        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ai_autodetection_enabled_internal
                .set_value(false, ctx)
                .unwrap();
        });
        AISettings::handle(&app).read(&app, |settings, ctx| {
            assert!(!*settings.ai_autodetection_enabled_internal.value());
            assert!(!settings.is_ai_autodetection_enabled(ctx));
        });
    });
}

#[test]
fn byop_compaction_settings_have_localized_labels() {
    for label in [
        ByopCompactionAuto::label(),
        ByopCompactionPrune::label(),
        ByopCompactionThresholdRatio::label(),
        ByopCompactionRetainRatio::label(),
        ByopCompactionHeadroomTokens::label(),
    ] {
        assert!(!label.is_empty());
    }
}

#[test]
fn switching_api_type_switches_a_default_base_url() {
    let mut provider = AgentProvider::new_empty();
    provider.set_api_type(AgentProviderApiType::OpenAi);
    assert_eq!(provider.base_url, "https://api.openai.com/v1/");
    provider.set_api_type(AgentProviderApiType::Anthropic);
    assert_eq!(provider.base_url, "https://api.anthropic.com/v1/");

    // The default written without its trailing slash still counts as the default.
    provider.base_url = "https://api.anthropic.com/v1".to_owned();
    provider.set_api_type(AgentProviderApiType::Ollama);
    assert_eq!(provider.base_url, "http://localhost:11434/");
    assert_eq!(provider.api_type, AgentProviderApiType::Ollama);
}

#[test]
fn switching_api_type_keeps_an_entered_base_url() {
    let mut provider = AgentProvider::new_empty();
    provider.base_url = "https://llm.example.com/v1".to_owned();
    provider.set_api_type(AgentProviderApiType::Anthropic);
    assert_eq!(provider.base_url, "https://llm.example.com/v1");
    assert_eq!(provider.effective_base_url(), "https://llm.example.com/v1");

    provider.base_url = "  ".to_owned();
    assert_eq!(
        provider.effective_base_url(),
        "https://api.anthropic.com/v1/"
    );
}

fn provider_with_models(models: Vec<AgentProviderModel>) -> AgentProvider {
    AgentProvider {
        models,
        ..AgentProvider::new_empty()
    }
}

fn found_by_api(id: &str) -> AgentProviderModel {
    AgentProviderModel {
        from_api: true,
        ..AgentProviderModel::from_id(id.to_owned())
    }
}

fn model_ids(provider: &AgentProvider) -> Vec<&str> {
    provider.models.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn syncing_with_the_api_removes_only_models_it_found_before() {
    let mut renamed = found_by_api("kept");
    renamed.name = "My name".to_owned();
    let mut provider = provider_with_models(vec![
        AgentProviderModel::from_id("added-by-hand".to_owned()),
        found_by_api("gone"),
        renamed,
    ]);

    let outcome = provider.sync_models_from_api(vec![
        ("kept".to_owned(), Some(128_000)),
        ("new".to_owned(), None),
        ("new".to_owned(), None),
    ]);

    assert_eq!(
        outcome,
        ModelSync::Synced {
            added: 1,
            removed: 1
        }
    );
    assert_eq!(model_ids(&provider), ["added-by-hand", "kept", "new"]);
    assert_eq!(provider.models[1].name, "My name");
    assert_eq!(provider.models[1].context_window, 128_000);
    assert!(!provider.models[0].from_api);
    assert!(provider.models[2].from_api);
}

#[test]
fn a_model_added_by_hand_stays_hand_added_when_the_api_lists_it() {
    let mut provider = provider_with_models(vec![AgentProviderModel::from_id("shared".to_owned())]);
    provider.sync_models_from_api(vec![("shared".to_owned(), None)]);
    provider.sync_models_from_api(vec![("other".to_owned(), None)]);
    assert_eq!(model_ids(&provider), ["shared", "other"]);
}

#[test]
fn an_empty_answer_from_the_api_leaves_the_list_alone() {
    let mut provider = provider_with_models(vec![found_by_api("a"), found_by_api("b")]);
    assert_eq!(
        provider.sync_models_from_api(Vec::new()),
        ModelSync::NothingFetched
    );
    assert_eq!(model_ids(&provider), ["a", "b"]);
}

#[test]
fn the_found_by_api_mark_round_trips_and_defaults_to_hand_added() {
    let old: AgentProviderModel = toml::from_str("id = \"old\"").unwrap();
    assert!(!old.from_api);

    let written = toml::to_string(&found_by_api("synced")).unwrap();
    let read: AgentProviderModel = toml::from_str(&written).unwrap();
    assert!(read.from_api);
    assert!(!toml::to_string(&old).unwrap().contains("from_api"));
}
