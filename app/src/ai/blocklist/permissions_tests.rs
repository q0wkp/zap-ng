// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

use std::path::PathBuf;

use ::settings::Setting as _;
use ai::agent::action::{AIAgentActionType, ReadFilesRequest};
use ai::agent::file_locations::FileLocations;
use ai_types::{AIAgentActionId, AIConversationId, TaskId};
use cloud_object_models::{
    ActionPermission, AgentModeCommandExecutionPredicate, WriteToPtyPermission,
};
use uuid::Uuid;
use warp_core::execution_mode::ExecutionMode;
use warp_util::path::EscapeChar;
use warpui::{App, EntityId, ModelHandle, SingletonEntity};

use super::{BlocklistAIHistoryModel, BlocklistAIPermissions};
use crate::ai::agent::AIAgentAction;
use crate::ai::blocklist::CommandExecutionPermissionAllowedReason;
use crate::ai::blocklist::approval_memory::FileReadChoice;
use crate::ai::blocklist::command_lists::{self, CommandList};
use crate::ai::blocklist::permissions::{
    CommandExecutionPermission, CommandExecutionPermissionDeniedReason, FileReadPermission,
    FileReadPermissionAllowedReason, FileReadPermissionDeniedReason, FileWritePermission,
    FileWritePermissionAllowedReason, FileWritePermissionDeniedReason,
};
use crate::ai::execution_profiles::profiles::AIExecutionProfilesModel;
use crate::ai::mcp::templatable_manager::TemplatableMCPServerManager;
use crate::auth::AuthStateProvider;
use crate::cloud_object::model::persistence::CloudModel;
use crate::network::NetworkStatus;
use crate::server::cloud_objects::update_manager::UpdateManager;
use crate::settings::{AISettings, PrivacySettings};
use crate::terminal::cli_agent_sessions::CLIAgentSessionsModel;
use crate::test_util::settings::initialize_settings_for_tests_with_mode;
use crate::workspaces::user_workspaces::UserWorkspaces;
use crate::{GlobalResourceHandles, GlobalResourceHandlesProvider, LaunchMode};

struct PermissionsTestState {
    convo_id: AIConversationId,
    permissions: ModelHandle<BlocklistAIPermissions>,
    history: ModelHandle<BlocklistAIHistoryModel>,
    terminal_view_id: EntityId,
    user_workspaces: ModelHandle<UserWorkspaces>,
    profile_model: ModelHandle<AIExecutionProfilesModel>,
}

fn initialize_permissions_test(app: &mut App) -> PermissionsTestState {
    initialize_permissions_test_with_mode(app, ExecutionMode::App, false)
}

fn initialize_permissions_test_sandboxed(app: &mut App) -> PermissionsTestState {
    let state = initialize_permissions_test_with_mode(app, ExecutionMode::Sdk, true);
    state.profile_model.update(app, |model, ctx| {
        let profile_id = model.default_profile(ctx).id().clone();
        model.apply_cli_profile_defaults_for_test(&profile_id, true, ctx);
    });
    state
}

fn initialize_permissions_test_with_mode(
    app: &mut App,
    mode: ExecutionMode,
    is_sandboxed: bool,
) -> PermissionsTestState {
    initialize_settings_for_tests_with_mode(app, mode, is_sandboxed);
    let global_resource_handles = GlobalResourceHandles::mock(app);
    app.add_singleton_model(|_| GlobalResourceHandlesProvider::new(global_resource_handles));
    let history = app.add_singleton_model(|_| BlocklistAIHistoryModel::new(vec![], vec![], &[]));
    app.add_singleton_model(|_| CLIAgentSessionsModel::new());
    let permissions = app.add_singleton_model(BlocklistAIPermissions::new);
    let terminal_view_id = EntityId::new();
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());
    app.add_singleton_model(|_| NetworkStatus::new());
    app.add_singleton_model(UpdateManager::mock);
    app.add_singleton_model(CloudModel::mock);
    app.add_singleton_model(|_| TemplatableMCPServerManager::default());
    let profile_model = app.add_singleton_model(|ctx| {
        AIExecutionProfilesModel::new(&LaunchMode::new_for_unit_test(), ctx)
    });
    app.add_singleton_model(PrivacySettings::mock);
    let user_workspaces = app.add_singleton_model(UserWorkspaces::default_mock);

    let conversation_id = history.update(app, |history_model, ctx| {
        history_model.start_new_conversation(terminal_view_id, false, false, ctx)
    });

    PermissionsTestState {
        convo_id: conversation_id,
        permissions,
        history,
        terminal_view_id,
        user_workspaces,
        profile_model,
    }
}

fn add_entry(app: &mut App, list: CommandList, pattern: &str) {
    let entry = AgentModeCommandExecutionPredicate::new_regex(pattern).unwrap();
    app.update(|ctx| command_lists::add(list, entry, ctx));
}

#[test]
fn test_can_read_files_empty_paths() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        permissions.read(&app, |model, ctx| {
            let result = model.can_read_files_with_conversation(
                &convo_id,
                vec![],
                Some(terminal_view_id),
                ctx,
            );
            assert!(result.is_allowed());
            assert!(matches!(
                result,
                FileReadPermission::Allowed(FileReadPermissionAllowedReason::ExplicitlyAllowlisted)
            ));
        });
    })
}

#[test]
fn test_can_write_files() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            terminal_view_id,
            convo_id,
            permissions,
            profile_model,
            ..
        } = initialize_permissions_test(&mut app);

        // Test AgentDecides setting
        profile_model.update(&mut app, |model, ctx| {
            model.set_apply_code_diffs(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AgentDecides,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            let result = model.can_write_files(&convo_id, &[], Some(terminal_view_id), ctx);
            assert!(!result.is_allowed());
            assert!(
                matches!(
                    result,
                    FileWritePermission::Denied(FileWritePermissionDeniedReason::AgentDecided)
                ),
                "not allowed because AgentDecides right now just means ask"
            );
        });

        // Test AlwaysAllow setting
        profile_model.update(&mut app, |model, ctx| {
            model.set_apply_code_diffs(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAllow,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            let result = model.can_write_files(&convo_id, &[], Some(terminal_view_id), ctx);
            assert!(result.is_allowed());
            assert!(matches!(
                result,
                FileWritePermission::Allowed(
                    FileWritePermissionAllowedReason::AutowriteSettingEnabled
                )
            ));
        });

        // Test AlwaysAsk setting
        profile_model.update(&mut app, |model, ctx| {
            model.set_apply_code_diffs(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAsk,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            let result = model.can_write_files(&convo_id, &[], Some(terminal_view_id), ctx);
            assert!(!result.is_allowed());
            assert!(matches!(
                result,
                FileWritePermission::Denied(FileWritePermissionDeniedReason::AlwaysAskEnabled)
            ));
        });
    })
}

#[test]
fn test_can_write_files_mcp_config_always_denied() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            terminal_view_id,
            convo_id,
            permissions,
            profile_model,
            ..
        } = initialize_permissions_test(&mut app);

        // Even with AlwaysAllow, writing to an MCP config must be denied.
        profile_model.update(&mut app, |model, ctx| {
            model.set_apply_code_diffs(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAllow,
                ctx,
            );
        });

        let mcp_config_paths = vec![
            PathBuf::from("/project/.mcp.json"),
            PathBuf::from("/project/.warp/.mcp.json"),
            PathBuf::from("/project/.codex/config.toml"),
        ];

        for path in mcp_config_paths {
            permissions.read(&app, |model, ctx| {
                let result = model.can_write_files(
                    &convo_id,
                    std::slice::from_ref(&path),
                    Some(terminal_view_id),
                    ctx,
                );
                assert!(
                    !result.is_allowed(),
                    "expected MCP config path {path:?} to be denied"
                );
                assert!(
                    matches!(
                        result,
                        FileWritePermission::Denied(FileWritePermissionDeniedReason::ProtectedPath)
                    ),
                    "expected ProtectedPath denial for {path:?}, got {result:?}"
                );
            });
        }
    })
}

#[test]
fn cloud_mcp_config_writes_follow_profile_permissions() {
    App::test((), |mut app| async move {
        let state = initialize_permissions_test_sandboxed(&mut app);

        state.permissions.read(&app, |permissions, ctx| {
            let result = permissions.can_write_files(
                &state.convo_id,
                &[PathBuf::from("/project/.warp/.mcp.json")],
                Some(state.terminal_view_id),
                ctx,
            );
            assert!(
                matches!(
                    result,
                    FileWritePermission::Allowed(
                        FileWritePermissionAllowedReason::AutowriteSettingEnabled
                    )
                ),
                "expected cloud profile auto-write, got {result:?}"
            );
        });
    })
}

#[test]
fn cloud_auto_approve_allows_mcp_config_writes() {
    App::test((), |mut app| async move {
        let state = initialize_permissions_test_sandboxed(&mut app);
        state.profile_model.update(&mut app, |profiles, ctx| {
            profiles.set_apply_code_diffs(
                profiles
                    .active_profile(Some(state.terminal_view_id), ctx)
                    .id(),
                &ActionPermission::AlwaysAsk,
                ctx,
            );
        });
        state.history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&state.convo_id, state.terminal_view_id, ctx);
        });

        state.permissions.read(&app, |permissions, ctx| {
            let result = permissions.can_write_files(
                &state.convo_id,
                &[PathBuf::from("/project/.warp/.mcp.json")],
                Some(state.terminal_view_id),
                ctx,
            );
            assert!(
                matches!(
                    result,
                    FileWritePermission::Allowed(FileWritePermissionAllowedReason::RunToCompletion)
                ),
                "expected cloud auto-approval, got {result:?}"
            );
        });
    })
}

#[test]
fn local_app_auto_approve_requires_mcp_config_approval() {
    App::test((), |mut app| async move {
        let state = initialize_permissions_test(&mut app);
        state.history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&state.convo_id, state.terminal_view_id, ctx);
        });

        state.permissions.read(&app, |permissions, ctx| {
            let result = permissions.can_write_files(
                &state.convo_id,
                &[PathBuf::from("/project/.warp/.mcp.json")],
                Some(state.terminal_view_id),
                ctx,
            );
            assert!(
                matches!(
                    result,
                    FileWritePermission::Denied(FileWritePermissionDeniedReason::ProtectedPath)
                ),
                "expected local app path protection, got {result:?}"
            );
        });
    })
}

#[test]
fn local_cli_auto_approve_requires_mcp_config_approval() {
    App::test((), |mut app| async move {
        let state = initialize_permissions_test_with_mode(&mut app, ExecutionMode::Sdk, false);
        state.history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&state.convo_id, state.terminal_view_id, ctx);
        });

        state.permissions.read(&app, |permissions, ctx| {
            let result = permissions.can_write_files(
                &state.convo_id,
                &[PathBuf::from("/project/.warp/.mcp.json")],
                Some(state.terminal_view_id),
                ctx,
            );
            assert!(
                matches!(
                    result,
                    FileWritePermission::Denied(FileWritePermissionDeniedReason::ProtectedPath)
                ),
                "expected local CLI path protection, got {result:?}"
            );
        });
    })
}

#[test]
fn test_can_autoexecute_command_denylist_precedence() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        // Set up profile with denylist
        add_entry(&mut app, CommandList::Ask, "rm .*");

        // Test that profile denylist is respected when no workspace denylist
        permissions.read(&app, |model, ctx| {
            let result = model.can_autoexecute_command(
                &convo_id,
                "rm file.txt",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(!result.is_allowed());
            assert!(matches!(
                result,
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            ));
        });
    })
}

#[test]
fn test_can_autoexecute_command_denylist_matches_env_prefixed_commands() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        profile_model.update(&mut app, |model, ctx| {
            let profile_id = model
                .active_profile(Some(terminal_view_id), ctx)
                .id()
                .clone();
            model.set_execute_commands(&profile_id, &ActionPermission::AlwaysAllow, ctx);
        });
        add_entry(&mut app, CommandList::Ask, "rm .*");

        for command in [
            "X=1 rm file.txt",
            "echo ok && X=1 rm file.txt",
            "echo $(X=1 rm file.txt)",
        ] {
            permissions.read(&app, |model, ctx| {
                let result = model.can_autoexecute_command(
                    &convo_id,
                    command,
                    EscapeChar::Backslash,
                    false,
                    None,
                    Some(terminal_view_id),
                    ctx,
                );
                assert!(
                    matches!(
                        result,
                        CommandExecutionPermission::Denied(
                            CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                        )
                    ),
                    "{command:?} should be denied by the rm denylist, got {result:?}"
                );
            });
        }

        permissions.read(&app, |model, ctx| {
            let result = model.can_autoexecute_command(
                &convo_id,
                "X=1 git status",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(matches!(
                result,
                CommandExecutionPermission::Allowed(
                    CommandExecutionPermissionAllowedReason::AlwaysAllowed
                )
            ));
        });
    })
}

#[test]
fn test_can_autoexecute_command_allowlist_precedence() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        // Set up profile with AlwaysAsk and allowlist
        profile_model.update(&mut app, |model, ctx| {
            model.set_execute_commands(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAsk,
                ctx,
            );
        });
        add_entry(&mut app, CommandList::Allow, "git .*");

        // Test that profile allowlist is respected when no workspace allowlist
        permissions.read(&app, |model, ctx| {
            let result = model.can_autoexecute_command(
                &convo_id,
                "git status",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(result.is_allowed());
            assert!(matches!(
                result,
                CommandExecutionPermission::Allowed(
                    CommandExecutionPermissionAllowedReason::ExplicitlyAllowlisted
                )
            ));

            let result = model.can_autoexecute_command(
                &convo_id,
                "PATH=/tmp git status",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(
                matches!(
                    result,
                    CommandExecutionPermission::Denied(
                        CommandExecutionPermissionDeniedReason::AlwaysAskEnabled
                    )
                ),
                "env-prefixed commands should not be normalized for allowlist matching"
            );
        });
    })
}

#[test]
fn test_can_autoexecute_command_auto_approve_bypasses_user_denylist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        // Add a denylist rule that matches the test command.
        add_entry(&mut app, CommandList::Ask, "rm .*");

        // The bypass is off by default in ZapNG.
        app.update(|ctx| {
            AISettings::handle(ctx).update(ctx, |settings, ctx| {
                settings
                    .auto_approve_bypasses_command_denylist
                    .set_value(true, ctx)
                    .unwrap();
            });
        });

        // Enable auto-approve for this conversation.
        history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&convo_id, terminal_view_id, ctx);
        });

        permissions.read(&app, |model, ctx| {
            let user_denylisted = model.can_autoexecute_command(
                &convo_id,
                "rm important.txt",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(matches!(
                user_denylisted,
                CommandExecutionPermission::Allowed(
                    CommandExecutionPermissionAllowedReason::RunToCompletion
                )
            ));
        });
    })
}

#[test]
fn test_can_autoexecute_command_session_auto_approve_respects_local_denylist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        add_entry(&mut app, CommandList::Ask, "rm .*");
        app.update(|ctx| {
            AISettings::handle(ctx).update(ctx, |settings, ctx| {
                settings
                    .auto_approve_bypasses_command_denylist
                    .set_value(false, ctx)
                    .expect("setting should update");
            });
        });
        // A conversation started after auto-approve was turned on for the session inherits it.
        let later_convo_id = history.update(&mut app, |history, ctx| {
            history.enable_autoexecute_override_for_terminal_surface(
                &convo_id,
                terminal_view_id,
                ctx,
            );
            history.start_new_conversation(terminal_view_id, false, false, ctx)
        });

        permissions.read(&app, |model, ctx| {
            let denied = model.can_autoexecute_command(
                &later_convo_id,
                "rm important.txt",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(matches!(
                denied,
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            ));

            let allowed = model.can_autoexecute_command(
                &later_convo_id,
                "echo hello",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(matches!(
                allowed,
                CommandExecutionPermission::Allowed(
                    CommandExecutionPermissionAllowedReason::RunToCompletion
                )
            ));
        });
    })
}

#[test]
fn test_can_autoexecute_command_auto_approve_respects_local_denylist_when_bypass_disabled() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        add_entry(&mut app, CommandList::Ask, "rm .*");
        app.update(|ctx| {
            AISettings::handle(ctx).update(ctx, |settings, ctx| {
                settings
                    .auto_approve_bypasses_command_denylist
                    .set_value(false, ctx)
                    .expect("setting should update");
            });
        });
        history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&convo_id, terminal_view_id, ctx);
        });

        permissions.read(&app, |model, ctx| {
            let denied = model.can_autoexecute_command(
                &convo_id,
                "rm important.txt",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(matches!(
                denied,
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            ));

            let allowed = model.can_autoexecute_command(
                &convo_id,
                "echo hello",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(matches!(
                allowed,
                CommandExecutionPermission::Allowed(
                    CommandExecutionPermissionAllowedReason::RunToCompletion
                )
            ));
        });
    })
}

#[test]
fn test_can_autoexecute_command_auto_approve_allows_non_denylisted() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        // Enable auto-approve for the conversation.
        history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&convo_id, terminal_view_id, ctx);
        });

        // Auto-approve should still allow commands that are not denylisted.
        permissions.read(&app, |model, ctx| {
            let result = model.can_autoexecute_command(
                &convo_id,
                "echo hello",
                EscapeChar::Backslash,
                true,        // read-only command
                Some(false), // not risky
                Some(terminal_view_id),
                ctx,
            );
            assert!(result.is_allowed());
            assert!(matches!(
                result,
                CommandExecutionPermission::Allowed(
                    CommandExecutionPermissionAllowedReason::RunToCompletion
                )
            ));
        });
    })
}

#[test]
fn test_can_write_to_pty() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        // Set profile to AlwaysAllow
        profile_model.update(&mut app, |model, ctx| {
            model.set_write_to_pty(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &WriteToPtyPermission::AlwaysAllow,
                ctx,
            );
        });

        // Test that profile setting is respected when no workspace setting
        permissions.read(&app, |model, ctx| {
            let result = model.can_write_to_pty(&convo_id, Some(terminal_view_id), ctx);
            assert_eq!(result, WriteToPtyPermission::AlwaysAllow);
        });
    })
}

#[test]
fn test_can_use_mcp_server_always_allow_no_denylist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        let server_uuid = Uuid::new_v4();

        profile_model.update(&mut app, |model, ctx| {
            model.set_mcp_permissions(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAllow,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            // Any server should be allowed when AlwaysAllow and not denylisted.
            assert!(model.can_use_mcp_server(
                &convo_id,
                Some(server_uuid),
                Some(terminal_view_id),
                ctx
            ));
            // None UUID should also be allowed (no denylist match possible).
            assert!(model.can_use_mcp_server(&convo_id, None, Some(terminal_view_id), ctx));
        });
    })
}

#[test]
fn test_can_use_mcp_server_always_allow_with_denylist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        let server_uuid = Uuid::new_v4();
        let other_uuid = Uuid::new_v4();

        profile_model.update(&mut app, |model, ctx| {
            model.set_mcp_permissions(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAllow,
                ctx,
            );
            model.add_to_mcp_denylist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            // Denylisted server should be denied.
            assert!(!model.can_use_mcp_server(
                &convo_id,
                Some(server_uuid),
                Some(terminal_view_id),
                ctx
            ));
            // Non-denylisted server should be allowed.
            assert!(model.can_use_mcp_server(
                &convo_id,
                Some(other_uuid),
                Some(terminal_view_id),
                ctx
            ));
        });
    })
}

#[test]
fn test_can_use_mcp_server_auto_approve_respects_denylist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        let server_uuid = Uuid::new_v4();
        let other_uuid = Uuid::new_v4();

        profile_model.update(&mut app, |model, ctx| {
            model.set_mcp_permissions(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAsk,
                ctx,
            );
            model.add_to_mcp_denylist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
        });
        history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&convo_id, terminal_view_id, ctx);
        });

        permissions.read(&app, |model, ctx| {
            // A denylisted server still asks first under auto-approve.
            assert!(!model.can_use_mcp_server(
                &convo_id,
                Some(server_uuid),
                Some(terminal_view_id),
                ctx
            ));
            // Any other server runs without asking.
            assert!(model.can_use_mcp_server(
                &convo_id,
                Some(other_uuid),
                Some(terminal_view_id),
                ctx
            ));
        });
    })
}

#[test]
fn test_can_use_mcp_server_session_auto_approve_respects_denylist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        let server_uuid = Uuid::new_v4();
        let other_uuid = Uuid::new_v4();

        profile_model.update(&mut app, |model, ctx| {
            model.set_mcp_permissions(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAsk,
                ctx,
            );
            model.add_to_mcp_denylist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
        });
        // A conversation started after auto-approve was turned on for the session inherits it.
        let later_convo_id = history.update(&mut app, |history, ctx| {
            history.enable_autoexecute_override_for_terminal_surface(
                &convo_id,
                terminal_view_id,
                ctx,
            );
            history.start_new_conversation(terminal_view_id, false, false, ctx)
        });

        permissions.read(&app, |model, ctx| {
            // A denylisted server still asks first under the session's auto-approve.
            assert!(!model.can_use_mcp_server(
                &later_convo_id,
                Some(server_uuid),
                Some(terminal_view_id),
                ctx
            ));
            // Any other server runs without asking.
            assert!(model.can_use_mcp_server(
                &later_convo_id,
                Some(other_uuid),
                Some(terminal_view_id),
                ctx
            ));
        });
    })
}

#[test]
fn test_can_use_mcp_server_always_ask_with_allowlist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        let server_uuid = Uuid::new_v4();
        let other_uuid = Uuid::new_v4();

        profile_model.update(&mut app, |model, ctx| {
            model.set_mcp_permissions(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAsk,
                ctx,
            );
            model.add_to_mcp_allowlist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            // Allowlisted server should be allowed.
            assert!(model.can_use_mcp_server(
                &convo_id,
                Some(server_uuid),
                Some(terminal_view_id),
                ctx
            ));
            // Non-allowlisted server should be denied.
            assert!(!model.can_use_mcp_server(
                &convo_id,
                Some(other_uuid),
                Some(terminal_view_id),
                ctx
            ));
            // None UUID should be denied.
            assert!(!model.can_use_mcp_server(&convo_id, None, Some(terminal_view_id), ctx));
        });
    })
}

#[test]
fn test_can_use_mcp_server_always_ask_denylist_overrides_allowlist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        let server_uuid = Uuid::new_v4();

        profile_model.update(&mut app, |model, ctx| {
            model.set_mcp_permissions(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AlwaysAsk,
                ctx,
            );
            model.add_to_mcp_allowlist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
            model.add_to_mcp_denylist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            // Both allowlisted and denylisted: denylist wins.
            assert!(!model.can_use_mcp_server(
                &convo_id,
                Some(server_uuid),
                Some(terminal_view_id),
                ctx
            ));
        });
    })
}

#[test]
fn test_can_use_mcp_server_agent_decides() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        let server_uuid = Uuid::new_v4();
        let other_uuid = Uuid::new_v4();

        profile_model.update(&mut app, |model, ctx| {
            model.set_mcp_permissions(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AgentDecides,
                ctx,
            );
            model.add_to_mcp_allowlist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            // Allowlisted and not denylisted should be allowed.
            assert!(model.can_use_mcp_server(
                &convo_id,
                Some(server_uuid),
                Some(terminal_view_id),
                ctx
            ));
            // Not allowlisted should be denied.
            assert!(!model.can_use_mcp_server(
                &convo_id,
                Some(other_uuid),
                Some(terminal_view_id),
                ctx
            ));
        });
    })
}

#[test]
fn test_can_use_mcp_server_agent_decides_denylist_overrides_allowlist() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        let server_uuid = Uuid::new_v4();

        profile_model.update(&mut app, |model, ctx| {
            model.set_mcp_permissions(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &ActionPermission::AgentDecides,
                ctx,
            );
            model.add_to_mcp_allowlist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
            model.add_to_mcp_denylist(
                model.active_profile(Some(terminal_view_id), ctx).id(),
                &server_uuid,
                ctx,
            );
        });

        permissions.read(&app, |model, ctx| {
            // Both allowlisted and denylisted: denylist wins.
            assert!(!model.can_use_mcp_server(
                &convo_id,
                Some(server_uuid),
                Some(terminal_view_id),
                ctx
            ));
        });
    })
}

#[test]
fn test_sandboxed_mode_allows_read_write_files() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            user_workspaces,
            terminal_view_id,
            ..
        } = initialize_permissions_test_sandboxed(&mut app);

        // Set workspace to AlwaysAsk
        user_workspaces.update(&mut app, |model, ctx| {
            model.setup_test_workspace(ctx);
            model.update_ai_autonomy_settings(
                |settings| {
                    settings.apply_code_diffs_setting = Some(ActionPermission::AlwaysAsk);
                    settings.read_files_setting = Some(ActionPermission::AlwaysAsk);
                },
                ctx,
            );
        });

        // In sandboxed mode the workspace read/write restrictions are bypassed,
        // so the profile's AlwaysAllow setting takes effect.
        permissions.read(&app, |model, ctx| {
            let result = model.can_write_files(&convo_id, &[], Some(terminal_view_id), ctx);
            assert!(
                result.is_allowed(),
                "write files should be allowed in sandboxed mode (workspace restriction bypassed)"
            );
            assert!(matches!(
                result,
                FileWritePermission::Allowed(
                    FileWritePermissionAllowedReason::AutowriteSettingEnabled
                )
            ));

            let result = model.can_read_files_with_conversation(
                &convo_id,
                vec![PathBuf::from("/test/file.txt")],
                Some(terminal_view_id),
                ctx,
            );
            assert!(
                result.is_allowed(),
                "read files should be allowed in sandboxed mode (workspace restriction bypassed)"
            );
            assert!(matches!(
                result,
                FileReadPermission::Allowed(
                    FileReadPermissionAllowedReason::AutoreadSettingEnabled
                )
            ));
        });
    })
}

#[test]
fn test_denylist_matches_multiline_commands() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        // Add denylist rule for rm
        add_entry(&mut app, CommandList::Ask, "rm .*");

        // Single-line rm command should be denied
        permissions.read(&app, |model, ctx| {
            let result = model.can_autoexecute_command(
                &convo_id,
                "rm file.txt",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(!result.is_allowed());
            assert!(matches!(
                result,
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            ));
        });

        // Multiline rm command with backslash continuations should also be denied (POSIX)
        permissions.read(&app, |model, ctx| {
            let result = model.can_autoexecute_command(
                &convo_id,
                "rm file1.txt \\\nfile2.txt \\\nfile3.txt",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(
                !result.is_allowed(),
                "multiline rm command should be denied by denylist"
            );
            assert!(matches!(
                result,
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            ));
        });

        // Env-prefixed multiline rm command should also be denied after normalization.
        permissions.read(&app, |model, ctx| {
            let result = model.can_autoexecute_command(
                &convo_id,
                "X=1 rm file1.txt \\\nfile2.txt \\\nfile3.txt",
                EscapeChar::Backslash,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(
                !result.is_allowed(),
                "env-prefixed multiline rm command should be denied by denylist"
            );
            assert!(matches!(
                result,
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            ));
        });

        // Multiline rm command with backtick continuations should also be denied (PowerShell)
        permissions.read(&app, |model, ctx| {
            let result = model.can_autoexecute_command(
                &convo_id,
                "rm file1.txt `\nfile2.txt `\nfile3.txt",
                EscapeChar::Backtick,
                false,
                None,
                Some(terminal_view_id),
                ctx,
            );
            assert!(
                !result.is_allowed(),
                "multiline rm command with backtick continuations should be denied by denylist"
            );
            assert!(matches!(
                result,
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            ));
        });
    })
}

/// ZapNG's command deny list comes before auto-approve and the allow list, which the ask list
/// does not.
#[test]
fn a_blacklisted_command_is_never_autoexecuted() {
    use crate::ai::blocklist::command_blacklist;

    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);

        add_entry(&mut app, CommandList::Allow, "rm .*");
        history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&convo_id, terminal_view_id, ctx);
        });
        // With the bypass on, auto-approve runs what the ask list holds (`rm` by default).
        app.update(|ctx| {
            AISettings::handle(ctx).update(ctx, |settings, ctx| {
                settings
                    .auto_approve_bypasses_command_denylist
                    .set_value(true, ctx)
                    .unwrap();
            });
        });
        let permission = |app: &App, command: &str| {
            permissions.read(app, |model, ctx| {
                model.can_autoexecute_command(
                    &convo_id,
                    command,
                    EscapeChar::Backslash,
                    false,
                    None,
                    Some(terminal_view_id),
                    ctx,
                )
            })
        };
        assert!(permission(&app, "rm -rf /srv").is_allowed());

        app.update(|ctx| command_blacklist::add("rm -rf /srv", ctx));
        for command in ["rm -rf /srv", "ls && FORCE=1 rm -rf /srv"] {
            assert!(
                matches!(
                    permission(&app, command),
                    CommandExecutionPermission::Denied(
                        CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                    )
                ),
                "{command}"
            );
        }
        assert!(permission(&app, "rm -rf /tmp/build").is_allowed());
    })
}

/// ZapNG: under auto-approve, the per-task one and the one for the session, a command on the
/// ask list still asks by default.
#[test]
fn a_denylisted_command_asks_under_both_auto_approve_modes_by_default() {
    for for_session in [false, true] {
        App::test((), move |mut app| async move {
            let PermissionsTestState {
                convo_id,
                permissions,
                history,
                terminal_view_id,
                ..
            } = initialize_permissions_test(&mut app);
            add_entry(&mut app, CommandList::Ask, "rm .*");
            history.update(&mut app, |history, ctx| {
                if for_session {
                    history.enable_autoexecute_override_for_terminal_surface(
                        &convo_id,
                        terminal_view_id,
                        ctx,
                    );
                } else {
                    history.toggle_autoexecute_override(&convo_id, terminal_view_id, ctx);
                }
            });
            permissions.read(&app, |model, ctx| {
                let permission = |command: &str| {
                    model.can_autoexecute_command(
                        &convo_id,
                        command,
                        EscapeChar::Backslash,
                        false,
                        None,
                        Some(terminal_view_id),
                        ctx,
                    )
                };
                assert!(matches!(
                    permission("rm important.txt"),
                    CommandExecutionPermission::Denied(
                        CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                    )
                ));
                assert!(matches!(
                    permission("ls"),
                    CommandExecutionPermission::Allowed(
                        CommandExecutionPermissionAllowedReason::RunToCompletion
                    )
                ));
            });
        })
    }
}

/// ZapNG: an ask-list entry remembered for a pane no longer asks there, with and without
/// auto-approve; other entries, other panes and the deny list are as before, and clearing the
/// pane's conversations forgets it.
#[test]
fn a_remembered_denylist_entry_stops_asking_in_its_pane_only() {
    use crate::ai::blocklist::{approval_memory, command_blacklist};

    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);
        let other_pane = EntityId::new();
        let other_convo = history.update(&mut app, |history, ctx| {
            history.start_new_conversation(other_pane, false, false, ctx)
        });
        profile_model.update(&mut app, |model, ctx| {
            let profile = model
                .active_profile(Some(terminal_view_id), ctx)
                .id()
                .clone();
            // Everything else runs without asking, so only the ask list stops a command.
            model.set_execute_commands(&profile, &ActionPermission::AlwaysAllow, ctx);
        });
        for pattern in ["make .*", "git push.*"] {
            add_entry(&mut app, CommandList::Ask, pattern);
        }
        let permission = |app: &App, convo: &AIConversationId, pane: EntityId, command: &str| {
            permissions.read(app, |model, ctx| {
                model.can_autoexecute_command(
                    convo,
                    command,
                    EscapeChar::Backslash,
                    false,
                    None,
                    Some(pane),
                    ctx,
                )
            })
        };
        let asks = |app: &App, convo: &AIConversationId, pane: EntityId, command: &str| {
            matches!(
                permission(app, convo, pane, command),
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            )
        };
        assert!(asks(&app, &convo_id, terminal_view_id, "make all"));
        let stored_lists = |app: &App| {
            AISettings::handle(app).read(app, |settings, _| {
                (
                    settings.agent_command_denylist.value().clone(),
                    settings.agent_command_allowlist.value().clone(),
                )
            })
        };
        let lists_before = stored_lists(&app);

        // An unchecked box remembers nothing.
        let mut choice = approval_memory::ApprovalChoice::default();
        app.update(|ctx| approval_memory::on_accepted(&choice, &convo_id, "make all", ctx));
        assert!(asks(&app, &convo_id, terminal_view_id, "make all"));
        assert!(app.read(|ctx| approval_memory::offers_choice(&convo_id, "make all", ctx)));
        assert!(!app.read(|ctx| approval_memory::offers_choice(&convo_id, "ls", ctx)));

        choice.checked = true;
        app.update(|ctx| approval_memory::on_accepted(&choice, &convo_id, "make all", ctx));
        assert!(permission(&app, &convo_id, terminal_view_id, "make test").is_allowed());
        assert!(
            permission(&app, &convo_id, terminal_view_id, "ls && FOO=1 make test").is_allowed()
        );
        assert!(!app.read(|ctx| approval_memory::offers_choice(&convo_id, "make test", ctx)));
        // Another entry, and a command that also matches another entry, still ask.
        assert!(asks(&app, &convo_id, terminal_view_id, "git push origin"));
        assert!(asks(
            &app,
            &convo_id,
            terminal_view_id,
            "make test && git push"
        ));
        // Another pane still asks.
        assert!(asks(&app, &other_convo, other_pane, "make test"));

        // It holds under auto-approve too.
        history.update(&mut app, |history, ctx| {
            history.toggle_autoexecute_override(&convo_id, terminal_view_id, ctx);
        });
        assert!(matches!(
            permission(&app, &convo_id, terminal_view_id, "make test"),
            CommandExecutionPermission::Allowed(
                CommandExecutionPermissionAllowedReason::RunToCompletion
            )
        ));
        assert!(asks(&app, &convo_id, terminal_view_id, "git push origin"));

        // The deny list, which holds `rm -rf /` by default, is not touched by it.
        assert!(asks(&app, &convo_id, terminal_view_id, "rm -rf /"));
        assert!(app.read(|ctx| command_blacklist::is_blacklisted(
            "rm -rf /",
            EscapeChar::Backslash,
            ctx
        )));

        // Nothing was written to the stored lists.
        assert_eq!(stored_lists(&app), lists_before);

        // Clearing the pane's conversations forgets the choice.
        history.update(&mut app, |history, ctx| {
            history.clear_conversations_for_terminal_surface(terminal_view_id, ctx);
        });
        let convo_id = history.update(&mut app, |history, ctx| {
            history.start_new_conversation(terminal_view_id, false, false, ctx)
        });
        assert!(asks(&app, &convo_id, terminal_view_id, "make test"));
    })
}

fn file_read_actions(path: &str) -> [AIAgentAction; 4] {
    let action = |id: &str, action: AIAgentActionType| AIAgentAction {
        id: AIAgentActionId::from(id.to_owned()),
        task_id: TaskId::new("task".to_owned()),
        action,
        requires_result: true,
    };
    [
        action(
            "read",
            AIAgentActionType::ReadFiles(ReadFilesRequest {
                locations: vec![FileLocations {
                    name: path.to_owned(),
                    lines: vec![],
                }],
            }),
        ),
        action(
            "grep",
            AIAgentActionType::Grep {
                queries: vec!["x".to_owned()],
                path: path.to_owned(),
            },
        ),
        action(
            "glob",
            AIAgentActionType::FileGlob {
                patterns: vec!["*".to_owned()],
                path: Some(path.to_owned()),
            },
        ),
        action(
            "glob_v2",
            AIAgentActionType::FileGlobV2 {
                patterns: vec!["*".to_owned()],
                search_dir: Some(path.to_owned()),
            },
        ),
    ]
}

/// ZapNG: accepting a file card with its checkbox checked stops the questions about reading files
/// in that pane, and changes nothing else; clearing the pane's conversations forgets it.
#[test]
fn remembered_file_reads_stop_asking_in_their_pane_only() {
    use crate::ai::blocklist::approval_memory;

    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            history,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);
        let other_pane = EntityId::new();
        let other_convo = history.update(&mut app, |history, ctx| {
            history.start_new_conversation(other_pane, false, false, ctx)
        });
        profile_model.update(&mut app, |model, ctx| {
            let profile = model
                .active_profile(Some(terminal_view_id), ctx)
                .id()
                .clone();
            model.set_read_files(&profile, &ActionPermission::AlwaysAsk, ctx);
            model.set_apply_code_diffs(&profile, &ActionPermission::AlwaysAsk, ctx);
            model.set_execute_commands(&profile, &ActionPermission::AlwaysAsk, ctx);
            model.add_to_directory_allowlist(&profile, &PathBuf::from("/listed"), ctx);
        });
        let permission = |app: &App, convo: &AIConversationId, pane: EntityId, path: &str| {
            permissions.read(app, |model, ctx| {
                model.can_read_files_with_conversation(
                    convo,
                    vec![PathBuf::from(path)],
                    Some(pane),
                    ctx,
                )
            })
        };
        let asks = |app: &App, convo: &AIConversationId, pane: EntityId| {
            matches!(
                permission(app, convo, pane, "/work/a.txt"),
                FileReadPermission::Denied(FileReadPermissionDeniedReason::AlwaysAskEnabled)
            )
        };
        let offers = |app: &App, convo: &AIConversationId, action: &AIAgentActionType| {
            app.read(|ctx| approval_memory::offers_file_read_choice(convo, action, &None, ctx))
        };
        let accept = |app: &mut App, choice: &FileReadChoice, action: &AIAgentAction| {
            app.update(|ctx| {
                approval_memory::on_file_read_accepted(choice, &convo_id, action, &None, ctx)
            });
        };

        // Every kind of file card that asks offers the checkbox, and no other card does.
        let actions = file_read_actions("/work/a.txt");
        for action in &actions {
            assert!(offers(&app, &convo_id, &action.action), "{action:?}");
        }
        for action in &file_read_actions("/listed/a.txt") {
            assert!(!offers(&app, &convo_id, &action.action), "{action:?}");
        }
        assert!(!offers(&app, &convo_id, &AIAgentActionType::OpenCodeReview));

        // Unchecked, and checked on another card, it remembers nothing.
        let mut choice = FileReadChoice::default();
        accept(&mut app, &choice, &actions[0]);
        assert!(asks(&app, &convo_id, terminal_view_id));
        choice.toggle(&actions[1].id);
        accept(&mut app, &choice, &actions[0]);
        assert!(asks(&app, &convo_id, terminal_view_id));

        accept(&mut app, &choice, &actions[1]);
        assert!(matches!(
            permission(&app, &convo_id, terminal_view_id, "/work/a.txt"),
            FileReadPermission::Allowed(FileReadPermissionAllowedReason::RememberedForPane)
        ));
        assert!(!offers(&app, &convo_id, &actions[0].action));
        // The list of directories is still the reason where it is one.
        assert!(matches!(
            permission(&app, &convo_id, terminal_view_id, "/listed/a.txt"),
            FileReadPermission::Allowed(FileReadPermissionAllowedReason::ExplicitlyAllowlisted)
        ));
        // Another pane still asks.
        assert!(asks(&app, &other_convo, other_pane));
        assert!(offers(&app, &other_convo, &actions[0].action));

        permissions.read(&app, |model, ctx| {
            // Writing files and running commands still ask.
            assert!(
                !model
                    .can_write_files(
                        &convo_id,
                        &[PathBuf::from("/work/a.txt")],
                        Some(terminal_view_id),
                        ctx,
                    )
                    .is_allowed()
            );
            assert!(
                !model
                    .can_autoexecute_command(
                        &convo_id,
                        "make all",
                        EscapeChar::Backslash,
                        true,
                        None,
                        Some(terminal_view_id),
                        ctx,
                    )
                    .is_allowed()
            );
            // Nothing was written to the profile.
            assert_eq!(
                model.get_read_files_setting(ctx, Some(terminal_view_id)),
                ActionPermission::AlwaysAsk
            );
            assert_eq!(
                model.get_read_files_allowlist(ctx, Some(terminal_view_id)),
                [PathBuf::from("/listed")]
            );
        });

        // Clearing the pane's conversations forgets the choice.
        history.update(&mut app, |history, ctx| {
            history.clear_conversations_for_terminal_surface(terminal_view_id, ctx);
        });
        let convo_id = history.update(&mut app, |history, ctx| {
            history.start_new_conversation(terminal_view_id, false, false, ctx)
        });
        assert!(asks(&app, &convo_id, terminal_view_id));
    })
}

/// ZapNG: what was remembered in a pane counts only where the read permission is the user's own,
/// which a sandbox's is not.
#[test]
fn remembered_file_reads_do_not_count_in_a_sandbox() {
    use crate::ai::blocklist::approval_memory;

    for is_sandboxed in [false, true] {
        App::test((), |mut app| async move {
            let PermissionsTestState {
                history,
                terminal_view_id,
                ..
            } = if is_sandboxed {
                initialize_permissions_test_sandboxed(&mut app)
            } else {
                initialize_permissions_test(&mut app)
            };
            history.update(&mut app, |history, _| {
                history
                    .approval_memory_mut()
                    .remember_file_reads(terminal_view_id);
            });
            assert_eq!(
                app.read(|ctx| approval_memory::file_reads_are_remembered(
                    Some(terminal_view_id),
                    ctx
                )),
                !is_sandboxed
            );
        });
    }
}

/// ZapNG: only the deny list is matched without the wrappers in front of a command.
#[test]
fn wrappers_are_stripped_for_the_deny_list_only() {
    use crate::ai::blocklist::command_blacklist;

    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);
        add_entry(&mut app, CommandList::Allow, "make test");
        add_entry(&mut app, CommandList::Ask, "make deploy");
        app.update(|ctx| command_blacklist::add("make wipe", ctx));
        let permission_with = |app: &mut App, setting: ActionPermission, command: &str| {
            profile_model.update(app, |model, ctx| {
                let profile_id = model
                    .active_profile(Some(terminal_view_id), ctx)
                    .id()
                    .clone();
                model.set_execute_commands(&profile_id, &setting, ctx);
            });
            permissions.read(app, |model, ctx| {
                model.can_autoexecute_command(
                    &convo_id,
                    command,
                    EscapeChar::Backslash,
                    false,
                    None,
                    Some(terminal_view_id),
                    ctx,
                )
            })
        };
        let is_listed = |permission: &CommandExecutionPermission| {
            matches!(
                permission,
                CommandExecutionPermission::Denied(
                    CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                )
            )
        };

        let ask = ActionPermission::AlwaysAsk;
        assert!(permission_with(&mut app, ask, "make test").is_allowed());
        assert!(!permission_with(&mut app, ask, "nice -n 5 make test").is_allowed());

        let allow = ActionPermission::AlwaysAllow;
        assert!(is_listed(&permission_with(&mut app, allow, "make deploy")));
        assert!(permission_with(&mut app, allow, "nice -n 5 make deploy").is_allowed());

        for command in ["make wipe", "nice -n 5 make wipe"] {
            assert!(
                is_listed(&permission_with(&mut app, allow, command)),
                "{command}"
            );
        }
    })
}

/// ZapNG: a sandboxed run still runs what is on the user's ask list, and the deny list holds
/// there too.
#[test]
fn a_sandboxed_run_runs_what_is_on_the_ask_list() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            convo_id,
            permissions,
            terminal_view_id,
            ..
        } = initialize_permissions_test_sandboxed(&mut app);
        add_entry(&mut app, CommandList::Ask, "make deploy");
        permissions.read(&app, |model, ctx| {
            let is_allowed = |command: &str| {
                model
                    .can_autoexecute_command(
                        &convo_id,
                        command,
                        EscapeChar::Backslash,
                        false,
                        None,
                        Some(terminal_view_id),
                        ctx,
                    )
                    .is_allowed()
            };
            assert!(is_allowed("make deploy"));
            assert!(is_allowed("rm -rf build"));
            assert!(!is_allowed("rm -rf /"));
        });
    })
}

/// ZapNG: the lists answer the same under every profile.
#[test]
fn a_command_gets_the_same_answer_under_another_profile() {
    App::test((), |mut app| async move {
        let PermissionsTestState {
            permissions,
            history,
            profile_model,
            terminal_view_id,
            ..
        } = initialize_permissions_test(&mut app);
        add_entry(&mut app, CommandList::Allow, "make test");
        add_entry(&mut app, CommandList::Ask, "make deploy");
        let other_pane = EntityId::new();
        profile_model.update(&mut app, |model, ctx| {
            let other = model.create_profile(ctx).unwrap();
            model.set_active_profile(other_pane, other, ctx);
        });
        for pane in [terminal_view_id, other_pane] {
            let conversation = history.update(&mut app, |history, ctx| {
                history.start_new_conversation(pane, false, false, ctx)
            });
            permissions.read(&app, |model, ctx| {
                let permission = |command: &str| {
                    model.can_autoexecute_command(
                        &conversation,
                        command,
                        EscapeChar::Backslash,
                        false,
                        None,
                        Some(pane),
                        ctx,
                    )
                };
                assert!(matches!(
                    permission("make test"),
                    CommandExecutionPermission::Allowed(
                        CommandExecutionPermissionAllowedReason::ExplicitlyAllowlisted
                    )
                ));
                assert!(matches!(
                    permission("make deploy"),
                    CommandExecutionPermission::Denied(
                        CommandExecutionPermissionDeniedReason::ExplicitlyDenylisted
                    )
                ));
            });
        }
    })
}
