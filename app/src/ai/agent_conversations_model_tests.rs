// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use std::collections::HashMap;
use std::sync::Arc;

use ai_types::{AIConversationId, AmbientAgentTaskId};
use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use persistence::model::AgentConversationData;
use warp_cli::agent::Harness;
use warp_features::FeatureFlag;
use warpui::{App, EntityId, ModelHandle, SingletonEntity};

use super::entry::{
    AgentConversationEntryId, AgentConversationNavigationSubject, AgentConversationProvenance,
};
use super::query::{DEFAULT_RESULT_COUNT, MAX_SEARCH_RESULTS};
use super::{
    AgentConversationsModel, AgentConversationsModelEvent, AgentManagementFilters,
    AgentRunDisplayStatus, ArtifactFilter, ConversationMetadata, ConversationUpdateKind,
    EnvironmentFilter, HarnessFilter, OwnerFilter, StatusFilter, query_conversation_entries,
};
use crate::ai::agent::api::ServerConversationToken;
use crate::ai::agent::conversation::{AIConversation, ConversationStatus};
use crate::ai::ambient_agents::task::{TaskCreatorInfo, TaskStatusMessage};
use crate::ai::ambient_agents::{
    AgentConfigSnapshot, AmbientAgentTask, AmbientAgentTaskState, HarnessConfig,
};
use crate::ai::artifacts::Artifact;
use crate::ai::blocklist::history_model::{
    BlocklistAIHistoryEvent, BlocklistAIHistoryModel, ConversationStatusUpdate,
};
use crate::ai::conversation_navigation::ConversationNavigationData;
use crate::auth::AuthStateProvider;
use crate::test_util::ai_agent_tasks::{create_api_task, create_message};
use crate::test_util::settings::initialize_settings_for_tests;
use crate::workspace::WorkspaceAction;

/// Creates a test task with specified creator UID and updated_at time
fn create_test_task(
    task_id: &str,
    creator_uid: &str,
    updated_at: DateTime<Utc>,
) -> AmbientAgentTask {
    AmbientAgentTask {
        task_id: task_id.parse().unwrap(),
        parent_run_id: None,
        title: format!("Task {task_id}"),
        state: AmbientAgentTaskState::Succeeded,
        prompt: "test".to_string(),
        created_at: updated_at,
        started_at: Some(updated_at),
        updated_at,
        status_message: None,
        source: None,
        session_id: None,
        session_link: None,
        creator: Some(TaskCreatorInfo {
            creator_type: "USER".to_string(),
            uid: creator_uid.to_string(),
            display_name: Some(format!("User {creator_uid}")),
        }),
        conversation_id: None,
        request_usage: None,
        agent_config_snapshot: None,
        artifacts: vec![],
        is_sandbox_running: false,
        last_event_sequence: None,
        children: vec![],
    }
}

type CapturedConversationUpdate = Mutex<Option<ConversationUpdateKind>>;

/// Test-only handler that mirrors the production view subscription: extracts the
/// `ConversationUpdated` payload and stashes it on a shared cell that test cases assert
/// against.
fn handle_agent_conversation_model_event(
    captured: &CapturedConversationUpdate,
    event: &AgentConversationsModelEvent,
) {
    if let AgentConversationsModelEvent::ConversationUpdated { kind } = event {
        *captured.lock() = Some(*kind);
    }
}

/// Subscribes a [`handle_agent_conversation_model_event`] capture cell to `model` and
/// returns the cell so individual cases can assert on the most recent emission without
/// re-implementing the subscription bookkeeping.
fn subscribe_to_conversation_updated(
    app: &mut App,
    model: &ModelHandle<AgentConversationsModel>,
) -> Arc<CapturedConversationUpdate> {
    let captured = Arc::new(Mutex::new(None));
    let captured_clone = captured.clone();
    app.update(|ctx| {
        ctx.subscribe_to_model(model, move |_, event, _| {
            handle_agent_conversation_model_event(&captured_clone, event);
        });
    });
    captured
}

#[test]
fn test_restored_conversation_emits_restored_kind() {
    App::test((), |mut app| async move {
        let _interactive_management_guard =
            FeatureFlag::InteractiveConversationManagementView.override_enabled(true);
        let agent_model = app.add_singleton_model(|_| create_test_model());
        let captured = subscribe_to_conversation_updated(&mut app, &agent_model);

        agent_model.update(&mut app, |model, ctx| {
            model.handle_history_event(
                &BlocklistAIHistoryEvent::UpdatedConversationStatus {
                    conversation_id: AIConversationId::new(),
                    terminal_surface_id: EntityId::new(),
                    update: ConversationStatusUpdate::Restored,
                    new_status: ConversationStatus::Success,
                },
                ctx,
            );
        });

        let captured = *captured.lock();
        assert_eq!(captured, Some(ConversationUpdateKind::Restored));
    });
}

#[test]
fn test_status_transition_emits_status_set_with_filter_buckets() {
    App::test((), |mut app| async move {
        let _interactive_management_guard =
            FeatureFlag::InteractiveConversationManagementView.override_enabled(true);
        let agent_model = app.add_singleton_model(|_| create_test_model());
        let captured = subscribe_to_conversation_updated(&mut app, &agent_model);

        agent_model.update(&mut app, |model, ctx| {
            model.handle_history_event(
                &BlocklistAIHistoryEvent::UpdatedConversationStatus {
                    conversation_id: AIConversationId::new(),
                    terminal_surface_id: EntityId::new(),
                    update: ConversationStatusUpdate::Changed {
                        prev_status: ConversationStatus::InProgress,
                    },
                    new_status: ConversationStatus::Success,
                },
                ctx,
            );
        });

        let captured = *captured.lock();
        assert_eq!(
            captured,
            Some(ConversationUpdateKind::StatusSet {
                prev_filter: StatusFilter::Working,
                new_filter: StatusFilter::Done,
            }),
        );
    });
}

#[test]
fn test_same_bucket_re_emission_emits_status_set_with_equal_filters() {
    App::test((), |mut app| async move {
        let _interactive_management_guard =
            FeatureFlag::InteractiveConversationManagementView.override_enabled(true);
        let agent_model = app.add_singleton_model(|_| create_test_model());
        let captured = subscribe_to_conversation_updated(&mut app, &agent_model);

        agent_model.update(&mut app, |model, ctx| {
            model.handle_history_event(
                &BlocklistAIHistoryEvent::UpdatedConversationStatus {
                    conversation_id: AIConversationId::new(),
                    terminal_surface_id: EntityId::new(),
                    update: ConversationStatusUpdate::Changed {
                        prev_status: ConversationStatus::InProgress,
                    },
                    new_status: ConversationStatus::InProgress,
                },
                ctx,
            );
        });

        let captured = *captured.lock();
        assert_eq!(
            captured,
            Some(ConversationUpdateKind::StatusSet {
                prev_filter: StatusFilter::Working,
                new_filter: StatusFilter::Working,
            }),
        );
    });
}

#[test]
fn test_title_update_refreshes_shadowing_task_title() {
    App::test((), |mut app| async move {
        let _interactive_management_guard =
            FeatureFlag::InteractiveConversationManagementView.override_enabled(true);
        initialize_settings_for_tests(&mut app);
        let global_resource_handles = crate::GlobalResourceHandles::mock(&mut app);
        app.add_singleton_model(|_| {
            crate::GlobalResourceHandlesProvider::new(global_resource_handles)
        });
        app.add_singleton_model(|_| AuthStateProvider::new_for_test());
        let history_model =
            app.add_singleton_model(|_| BlocklistAIHistoryModel::new(vec![], vec![], &[]));
        let agent_model = app.add_singleton_model(|_| create_test_model());
        let captured = subscribe_to_conversation_updated(&mut app, &agent_model);

        let terminal_view_id = EntityId::new();
        let conversation_id = AIConversationId::new();
        let server_token = "rename-token";
        let task_id = make_uuid(3900);

        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: Some(server_token.to_string()),
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: None,
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        history_model.update(&mut app, |model, ctx| {
            model.restore_conversations(terminal_view_id, vec![conversation], ctx);
            model.apply_conversation_title(
                conversation_id,
                "Renamed conversation".to_string(),
                ctx,
            );
        });

        agent_model.update(&mut app, |model, _| {
            let mut task = create_test_task(&task_id, "user-a", Utc::now());
            task.title = "Old task title".to_string();
            task.conversation_id = Some(server_token.to_string());
            model.tasks.insert(task.task_id, task);
        });

        agent_model.update(&mut app, |model, ctx| {
            model.handle_history_event(
                &BlocklistAIHistoryEvent::UpdatedConversationTitle {
                    terminal_surface_id: Some(terminal_view_id),
                    conversation_id,
                    title: "Renamed conversation".to_string(),
                },
                ctx,
            );
        });

        assert_eq!(*captured.lock(), Some(ConversationUpdateKind::TitleChanged));
        agent_model.read(&app, |model, ctx| {
            let task_id: AmbientAgentTaskId = task_id.parse().unwrap();
            assert_eq!(
                model.get_task_data(&task_id).map(|task| task.title),
                Some("Renamed conversation".to_string()),
            );
            let entry = model
                .get_entry_by_id(&AgentConversationEntryId::AmbientRun(task_id), ctx)
                .expect("task-backed entry should exist");
            assert_eq!(entry.display.title, "Renamed conversation");
        });
    });
}

#[test]
fn test_display_status_uses_setup_task_states() {
    App::test((), |mut app| async move {
        let now = Utc::now();
        let test_cases = [
            (
                AmbientAgentTaskState::Queued,
                AgentRunDisplayStatus::TaskQueued,
            ),
            (
                AmbientAgentTaskState::Pending,
                AgentRunDisplayStatus::TaskPending,
            ),
            (
                AmbientAgentTaskState::Claimed,
                AgentRunDisplayStatus::TaskClaimed,
            ),
        ];

        app.update(|ctx| {
            for (index, (task_state, expected_status)) in test_cases.into_iter().enumerate() {
                let mut task = create_test_task(&make_uuid(index + 4000), "user-a", now);
                task.state = task_state;
                assert_eq!(
                    AgentRunDisplayStatus::from_task(&task, ctx),
                    expected_status
                );
            }
        });
    });
}

#[test]
fn test_display_status_uses_matching_conversation_for_in_progress_task() {
    App::test((), |mut app| async move {
        let history_model =
            app.add_singleton_model(|_| BlocklistAIHistoryModel::new(vec![], vec![], &[]));

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let terminal_view_id = EntityId::new();
        let task_id = make_uuid(4003);

        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: None,
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: Some(task_id.clone()),
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        history_model.update(&mut app, |model, ctx| {
            model.restore_conversations(terminal_view_id, vec![conversation], ctx);
            model.update_conversation_status(
                terminal_view_id,
                conversation_id,
                ConversationStatus::Success,
                ctx,
            );
        });

        let mut task = create_test_task(&task_id, "user-a", now);
        task.state = AmbientAgentTaskState::InProgress;

        app.update(|ctx| {
            let display_status = AgentRunDisplayStatus::from_task(&task, ctx);
            assert_eq!(display_status, AgentRunDisplayStatus::ConversationSucceeded);
            assert_eq!(display_status.status_filter(), StatusFilter::Done);
            assert!(!display_status.is_cancellable());
            assert!(!display_status.is_working());
        });
    });
}

#[test]
fn test_display_status_updates_when_blocked_conversation_resumes() {
    App::test((), |mut app| async move {
        let history_model =
            app.add_singleton_model(|_| BlocklistAIHistoryModel::new(vec![], vec![], &[]));

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let terminal_view_id = EntityId::new();
        let task_id = make_uuid(4006);

        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: None,
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: Some(task_id.clone()),
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        history_model.update(&mut app, |model, ctx| {
            model.restore_conversations(terminal_view_id, vec![conversation], ctx);
            model.update_conversation_status(
                terminal_view_id,
                conversation_id,
                ConversationStatus::Blocked {
                    blocked_action: "waiting for approval".to_string(),
                },
                ctx,
            );
        });

        let mut task = create_test_task(&task_id, "user-a", now);
        task.state = AmbientAgentTaskState::InProgress;

        app.update(|ctx| {
            let display_status = AgentRunDisplayStatus::from_task(&task, ctx);
            assert!(matches!(
                display_status,
                AgentRunDisplayStatus::ConversationBlocked { .. }
            ));
            assert_eq!(display_status.status_filter(), StatusFilter::Failed);
            assert!(!display_status.is_cancellable());
        });

        history_model.update(&mut app, |model, ctx| {
            model.update_conversation_status(
                terminal_view_id,
                conversation_id,
                ConversationStatus::InProgress,
                ctx,
            );
        });

        app.update(|ctx| {
            let display_status = AgentRunDisplayStatus::from_task(&task, ctx);
            assert_eq!(
                display_status,
                AgentRunDisplayStatus::ConversationInProgress
            );
            assert_eq!(display_status.status_filter(), StatusFilter::Working);
            assert!(display_status.is_cancellable());
            assert!(display_status.is_working());
        });
    });
}

#[test]
fn test_display_status_terminal_task_state_overrides_matching_conversation() {
    App::test((), |mut app| async move {
        let history_model =
            app.add_singleton_model(|_| BlocklistAIHistoryModel::new(vec![], vec![], &[]));

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let terminal_view_id = EntityId::new();
        let task_id = make_uuid(4004);

        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: None,
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: Some(task_id.clone()),
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        history_model.update(&mut app, |model, ctx| {
            model.restore_conversations(terminal_view_id, vec![conversation], ctx);
            model.update_conversation_status(
                terminal_view_id,
                conversation_id,
                ConversationStatus::Error,
                ctx,
            );
        });

        let mut task = create_test_task(&task_id, "user-a", now);
        task.state = AmbientAgentTaskState::Succeeded;

        app.update(|ctx| {
            assert_eq!(
                AgentRunDisplayStatus::from_task(&task, ctx),
                AgentRunDisplayStatus::TaskSucceeded
            );
        });
    });
}

#[test]
fn test_status_filter_uses_display_status_for_task_backed_conversations() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        let history_model = BlocklistAIHistoryModel::handle(&app);

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let terminal_view_id = EntityId::new();
        let task_id = make_uuid(4005);

        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: None,
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: Some(task_id.clone()),
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        history_model.update(&mut app, |model, ctx| {
            model.restore_conversations(terminal_view_id, vec![conversation], ctx);
            model.update_conversation_status(
                terminal_view_id,
                conversation_id,
                ConversationStatus::Success,
                ctx,
            );
        });

        let mut model = create_test_model();
        let mut task = create_test_task(&task_id, "user-a", now);
        task.state = AmbientAgentTaskState::InProgress;
        model.tasks.insert(task.task_id, task.clone());
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Conversation"),
        );

        app.update(|ctx| {
            let done_items = model.get_entries(
                &AgentManagementFilters {
                    owners: OwnerFilter::All,
                    status: StatusFilter::Done,
                    ..Default::default()
                },
                ctx,
            );
            assert_eq!(done_items.len(), 1);
            assert_eq!(
                done_items.first().map(|entry| entry.id),
                Some(AgentConversationEntryId::AmbientRun(task.task_id))
            );

            let working_items = model.get_entries(
                &AgentManagementFilters {
                    owners: OwnerFilter::All,
                    status: StatusFilter::Working,
                    ..Default::default()
                },
                ctx,
            );
            assert!(working_items.is_empty());
        });
    });
}

/// Helper to generate a unique UUID for task IDs
fn make_uuid(index: usize) -> String {
    format!("550e8400-e29b-41d4-a716-{:012}", index)
}

fn create_test_model() -> AgentConversationsModel {
    AgentConversationsModel {
        tasks: HashMap::new(),
        conversations: HashMap::new(),
        active_data_consumers_per_window: HashMap::new(),
        has_finished_initial_load: false,
        manually_opened_task_ids: Default::default(),
    }
}

#[test]
fn conversation_query_caps_recent_entries_and_places_newest_last() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        let now = Utc::now();
        let mut model = create_test_model();
        for index in 0..55 {
            let task_id = make_uuid(9000 + index);
            let mut task =
                create_test_task(&task_id, "user-a", now - Duration::seconds(index as i64));
            task.title = format!("Conversation {index}");
            model.tasks.insert(task.task_id, task);
        }

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);
            let results = query_conversation_entries(entries, "");

            assert_eq!(results.len(), DEFAULT_RESULT_COUNT);
            assert_eq!(
                results
                    .first()
                    .map(|result| result.entry.display.title.as_str()),
                Some("Conversation 49")
            );
            assert_eq!(
                results
                    .last()
                    .map(|result| result.entry.display.title.as_str()),
                Some("Conversation 0")
            );
            assert!(
                !results
                    .iter()
                    .any(|result| result.entry.display.title == "Conversation 50")
            );
        });
    });
}

#[test]
fn conversation_query_filters_titles_and_caps_best_fuzzy_results() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        let now = Utc::now();
        let mut model = create_test_model();
        for index in 0..=MAX_SEARCH_RESULTS + 2 {
            let task_id = make_uuid(9100 + index);
            let mut task =
                create_test_task(&task_id, "user-a", now - Duration::seconds(index as i64));
            task.title = if index == 1 {
                "Fix unit tests".to_owned()
            } else {
                format!("Deploy service {index}")
            };
            model.tasks.insert(task.task_id, task);
        }

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);
            let results = query_conversation_entries(entries, "deploy");

            assert_eq!(results.len(), MAX_SEARCH_RESULTS);
            assert!(
                results
                    .iter()
                    .all(|result| result.entry.display.title.contains("Deploy"))
            );
            assert!(results.windows(2).all(|window| {
                window[0].title_match.as_ref().unwrap().score
                    <= window[1].title_match.as_ref().unwrap().score
            }));
        });
    });
}

#[test]
fn conversation_query_orders_equal_fuzzy_scores_by_recency() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        let now = Utc::now();
        let mut model = create_test_model();
        for index in [0, 2, 1] {
            let task_id = make_uuid(9700 + index);
            let mut task =
                create_test_task(&task_id, "user-a", now - Duration::seconds(index as i64));
            task.title = "Deploy service".to_owned();
            model.tasks.insert(task.task_id, task);
        }

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);
            let results = query_conversation_entries(entries, "deploy");

            assert!(results.windows(2).all(|window| {
                window[0].entry.display.last_updated <= window[1].entry.display.last_updated
            }));
        });
    });
}

fn create_test_conversation_metadata(
    conversation_id: AIConversationId,
    title: &str,
) -> ConversationMetadata {
    ConversationMetadata {
        nav_data: ConversationNavigationData {
            id: conversation_id,
            title: title.to_string(),
            initial_query: None,
            last_updated: chrono::Local::now(),
            terminal_view_id: None,
            window_id: None,
            pane_view_locator: None,
            initial_working_directory: None,
            latest_working_directory: None,
            is_selected: false,
            is_in_active_pane: false,
            is_closed: false,
            server_conversation_token: None,
        },
    }
}

fn create_restored_conversation(
    conversation_id: AIConversationId,
    root_task_id: &str,
    conversation_data: AgentConversationData,
) -> AIConversation {
    let task = create_api_task(
        root_task_id,
        vec![create_message(
            &format!("{root_task_id}-message"),
            root_task_id,
        )],
    );

    AIConversation::new_restored(conversation_id, vec![task], Some(conversation_data))
        .expect("restored conversation should build")
}

fn all_owner_filters() -> AgentManagementFilters {
    AgentManagementFilters {
        owners: OwnerFilter::All,
        ..Default::default()
    }
}

fn add_entry_projection_test_models(app: &mut App) {
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());
    app.add_singleton_model(|_| BlocklistAIHistoryModel::new(vec![], vec![], &[]));
}

#[test]
fn test_get_entries_includes_task_only_entry() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let now = Utc::now();
        let mut model = create_test_model();
        let task = create_test_task(&make_uuid(8100), "user-a", now);
        model.tasks.insert(task.task_id, task.clone());

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);

            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            assert_eq!(entry.id, AgentConversationEntryId::AmbientRun(task.task_id));
            assert_eq!(entry.identity.ambient_agent_task_id, Some(task.task_id));
            assert_eq!(entry.identity.local_conversation_id, None);
            assert_eq!(entry.provenance, AgentConversationProvenance::AmbientRun);
            assert!(entry.backing.has_ambient_run);
            assert!(!entry.backing.has_loaded_conversation);
        });
    });
}

#[test]
fn test_get_entries_includes_local_only_entry() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let conversation_id = AIConversationId::new();
        let mut model = create_test_model();
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Local conversation"),
        );

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);

            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            assert_eq!(
                entry.id,
                AgentConversationEntryId::Conversation(conversation_id)
            );
            assert_eq!(entry.identity.local_conversation_id, Some(conversation_id));
            assert_eq!(entry.identity.ambient_agent_task_id, None);
            assert_eq!(
                entry.provenance,
                AgentConversationProvenance::LocalInteractive
            );
            assert_eq!(entry.display.title, "Local conversation");
        });
    });
}

#[test]
fn test_get_entries_excludes_child_agent_task() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let now = Utc::now();
        let mut model = create_test_model();

        let parent_task = create_test_task(&make_uuid(9001), "user-a", now);
        model.tasks.insert(parent_task.task_id, parent_task.clone());

        // A cloud child run carries `parent_run_id`; it must not surface as a
        // standalone (cloud) entry.
        let mut child_task = create_test_task(&make_uuid(9002), "user-a", now);
        child_task.parent_run_id = Some(make_uuid(9001));
        model.tasks.insert(child_task.task_id, child_task.clone());

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);
            assert_eq!(entries.len(), 1);
            assert_eq!(
                entries[0].id,
                AgentConversationEntryId::AmbientRun(parent_task.task_id)
            );
        });
    });
}

#[test]
fn test_get_entries_excludes_conversation_shadowed_by_child_task() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        let history_model = BlocklistAIHistoryModel::handle(&app);
        let terminal_view_id = EntityId::new();
        let now = Utc::now();

        // A local conversation whose own metadata carries no parent linkage;
        // its only orchestration tie is that a child task points at it via
        // the server conversation token.
        let conversation_id = AIConversationId::new();
        let conversation = create_restored_conversation(
            conversation_id,
            "shadowed-root",
            AgentConversationData {
                server_conversation_token: Some("child-token".to_string()),
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: Some("Agent 1".to_string()),
                parent_conversation_id: None,
                run_id: None,
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );
        history_model.update(&mut app, |model, ctx| {
            model.restore_conversations(terminal_view_id, vec![conversation], ctx);
        });

        let mut model = create_test_model();
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Shadowed conversation"),
        );
        let mut child_task = create_test_task(&make_uuid(9002), "user-a", now);
        child_task.parent_run_id = Some(make_uuid(9001));
        child_task.conversation_id = Some("child-token".to_string());
        model.tasks.insert(child_task.task_id, child_task);

        app.update(|ctx| {
            assert!(
                model.get_entries(&all_owner_filters(), ctx).is_empty(),
                "a conversation shadowed by a child task must be hidden with it"
            );
            assert!(
                !model.has_items(ctx),
                "a conversation shadowed by a child task must not count as a visible item"
            );
        });
    });
}

#[test]
fn test_conversation_metadata_child_predicate_matches_conversation() {
    use crate::ai::blocklist::history_model::AIConversationMetadata;

    // Non-child conversation: neither representation reports a child.
    let plain = AIConversation::new(false);
    let plain_metadata = AIConversationMetadata::from(&plain);
    assert!(!plain.is_child_agent_conversation());
    assert_eq!(
        plain_metadata.is_child_agent_conversation(),
        plain.is_child_agent_conversation()
    );

    // Child conversation: the metadata predicate matches the conversation's.
    let mut child = AIConversation::new(false);
    child.set_parent_conversation_id(AIConversationId::new());
    let child_metadata = AIConversationMetadata::from(&child);
    assert!(child.is_child_agent_conversation());
    assert_eq!(
        child_metadata.is_child_agent_conversation(),
        child.is_child_agent_conversation()
    );
}

#[test]
fn test_has_items_ignores_child_agent_tasks() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        let now = Utc::now();

        // A model containing only a child task produces no visible entries, so
        // `has_items` must report empty (matching `get_entries`).
        let mut child_only = create_test_model();
        let mut child_task = create_test_task(&make_uuid(9101), "user-a", now);
        child_task.parent_run_id = Some(make_uuid(9100));
        child_only.tasks.insert(child_task.task_id, child_task);

        // A model with a normal (non-child) task has visible items.
        let mut with_parent = create_test_model();
        let parent_task = create_test_task(&make_uuid(9102), "user-a", now);
        with_parent.tasks.insert(parent_task.task_id, parent_task);

        app.update(|ctx| {
            assert!(
                !child_only.has_items(ctx),
                "a child-only model should be treated as empty"
            );
            assert!(
                with_parent.has_items(ctx),
                "a model with a non-child task should have items"
            );
        });
    });
}

#[test]
fn test_get_entries_merges_task_and_local_conversation_by_run_id() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let task_id = make_uuid(8101);
        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: None,
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: Some(task_id.clone()),
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        BlocklistAIHistoryModel::handle(&app).update(&mut app, |model, ctx| {
            model.restore_conversations(EntityId::new(), vec![conversation], ctx);
        });

        let mut model = create_test_model();
        let task = create_test_task(&task_id, "user-a", now);
        model.tasks.insert(task.task_id, task.clone());
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Conversation"),
        );

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);

            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            assert_eq!(entry.id, AgentConversationEntryId::AmbientRun(task.task_id));
            assert_eq!(entry.identity.local_conversation_id, Some(conversation_id));
            assert_eq!(entry.identity.ambient_agent_task_id, Some(task.task_id));
            assert!(entry.backing.has_loaded_conversation);
        });
    });
}

#[test]
fn test_get_entries_merges_task_and_local_conversation_by_server_token() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let server_token = "entry-server-token";
        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: Some(server_token.to_string()),
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: None,
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        BlocklistAIHistoryModel::handle(&app).update(&mut app, |model, ctx| {
            model.restore_conversations(EntityId::new(), vec![conversation], ctx);
        });

        let mut model = create_test_model();
        let mut task = create_test_task(&make_uuid(8102), "user-a", now);
        task.conversation_id = Some(server_token.to_string());
        model.tasks.insert(task.task_id, task.clone());
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Conversation"),
        );

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);

            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            assert_eq!(entry.id, AgentConversationEntryId::AmbientRun(task.task_id));
            assert_eq!(entry.identity.local_conversation_id, Some(conversation_id));
            assert_eq!(
                entry
                    .identity
                    .server_conversation_token
                    .as_ref()
                    .map(|t| t.as_str()),
                Some(server_token)
            );
        });
    });
}

#[test]
fn test_get_entries_keeps_unrelated_task_and_conversation_entries() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let mut model = create_test_model();
        let mut task = create_test_task(&make_uuid(8103), "user-a", now);
        task.conversation_id = Some("different-token".to_string());
        model.tasks.insert(task.task_id, task.clone());
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Conversation"),
        );

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);

            assert_eq!(entries.len(), 2);
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.id == AgentConversationEntryId::AmbientRun(task.task_id))
            );
            assert!(entries.iter().any(|entry| {
                entry.id == AgentConversationEntryId::Conversation(conversation_id)
            }));
        });
    });
}

#[test]
fn test_environment_none_filter_includes_conversations() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let now = Utc::now();

        let mut model = create_test_model();

        // Task with no environment.
        let task_no_env = create_test_task(&make_uuid(1), "user-a", now);
        model.tasks.insert(task_no_env.task_id, task_no_env.clone());

        // Task with an environment (should be excluded when filtering for None).
        let mut task_with_env = create_test_task(&make_uuid(2), "user-b", now);
        task_with_env.agent_config_snapshot = Some(AgentConfigSnapshot {
            environment_id: Some("env_123".to_string()),
            ..Default::default()
        });
        model
            .tasks
            .insert(task_with_env.task_id, task_with_env.clone());

        // Local conversation (environment_id is always None) should be included.
        let conversation_id = AIConversationId::new();
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Test conversation"),
        );

        let filters = AgentManagementFilters {
            owners: OwnerFilter::All,
            environment: EnvironmentFilter::NoEnvironment,
            ..Default::default()
        };

        app.update(|ctx| {
            let entries = model.get_entries(&filters, ctx);

            assert!(
                entries.iter().any(
                    |entry| entry.id == AgentConversationEntryId::Conversation(conversation_id)
                ),
                "expected Environment=None filter to include conversations"
            );
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.id
                        == AgentConversationEntryId::AmbientRun(task_no_env.task_id)),
                "expected Environment=None filter to include tasks without an environment"
            );
            assert!(
                !entries
                    .iter()
                    .any(|entry| entry.id
                        == AgentConversationEntryId::AmbientRun(task_with_env.task_id)),
                "expected Environment=None filter to exclude tasks with an environment"
            );
        });
    })
}

#[test]
fn test_file_artifact_filter_matches_only_items_with_file_artifacts() {
    let artifacts_with_file = vec![Artifact::File {
        artifact_uid: "artifact-file-1".to_string(),
        filepath: "outputs/report.txt".to_string(),
        filename: "report.txt".to_string(),
        mime_type: "text/plain".to_string(),
        description: Some("Daily summary".to_string()),
        size_bytes: Some(42),
    }];
    let artifacts_with_pr = vec![Artifact::PullRequest {
        url: "https://github.com/org/repo/pull/1".to_string(),
        branch: "main".to_string(),
        repo: Some("repo".to_string()),
        number: Some(1),
    }];

    assert!(super::artifacts_match_filter(
        &artifacts_with_file,
        &ArtifactFilter::File,
    ));
    assert!(!super::artifacts_match_filter(
        &artifacts_with_pr,
        &ArtifactFilter::File,
    ));
    assert!(super::artifacts_match_filter(
        &artifacts_with_file,
        &ArtifactFilter::All,
    ));
}

#[test]
fn test_task_status_maps_blocked_state_to_blocked() {
    App::test((), |mut app| async move {
        let now = Utc::now();
        let mut task = create_test_task(&make_uuid(999), "user-a", now);
        task.state = AmbientAgentTaskState::Blocked;
        task.status_message = Some(TaskStatusMessage {
            message: "Needs clarification".to_string(),
        });

        app.update(|ctx| {
            let status = AgentRunDisplayStatus::from_task(&task, ctx).to_conversation_status();
            match status {
                ConversationStatus::Blocked { blocked_action } => {
                    assert_eq!(blocked_action, "Needs clarification");
                }
                other => panic!("expected blocked status, got {other:?}"),
            }
        });
    });
}

#[test]
fn test_get_entries_prefers_task_when_task_id_matches_conversation_run_id() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        let history_model = BlocklistAIHistoryModel::handle(&app);

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let task_id = make_uuid(3000);

        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: None,
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: Some(task_id.clone()),
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        history_model.update(&mut app, |model, ctx| {
            model.restore_conversations(EntityId::new(), vec![conversation], ctx);
        });

        let mut model = create_test_model();
        let mut task = create_test_task(&task_id, "user-a", now);
        task.conversation_id = None;
        model.tasks.insert(task.task_id, task.clone());
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Conversation"),
        );

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);

            assert_eq!(entries.len(), 1);
            assert_eq!(
                entries[0].id,
                AgentConversationEntryId::AmbientRun(task.task_id)
            );
            assert_eq!(
                entries[0].identity.local_conversation_id,
                Some(conversation_id)
            );
        });
    });
}

#[test]
fn test_get_entries_prefers_task_when_server_token_matches() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        let history_model = BlocklistAIHistoryModel::handle(&app);

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let server_token = "server-token-123";

        let conversation = create_restored_conversation(
            conversation_id,
            "root-task",
            AgentConversationData {
                server_conversation_token: Some(server_token.to_string()),
                conversation_usage_metadata: None,
                reverted_action_ids: None,
                forked_from_server_conversation_token: None,
                artifacts_json: None,
                parent_agent_id: None,
                agent_name: None,
                parent_conversation_id: None,
                run_id: None,
                autoexecute_override: None,
                last_event_sequence: None,
                compaction_state_json: None,
                byop_repair_state_json: None,
                cli_subagent_block_snapshots_json: None,
            },
        );

        history_model.update(&mut app, |model, ctx| {
            model.restore_conversations(EntityId::new(), vec![conversation], ctx);
        });

        let mut model = create_test_model();
        let mut task = create_test_task(&make_uuid(3001), "user-a", now);
        task.conversation_id = Some(server_token.to_string());
        model.tasks.insert(task.task_id, task.clone());
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Conversation"),
        );

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);

            assert_eq!(entries.len(), 1);
            assert_eq!(
                entries[0].id,
                AgentConversationEntryId::AmbientRun(task.task_id)
            );
            assert_eq!(
                entries[0].identity.local_conversation_id,
                Some(conversation_id)
            );
        });
    });
}

#[test]
fn test_get_entries_keeps_unrelated_tasks_and_conversations() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let now = Utc::now();
        let conversation_id = AIConversationId::new();
        let mut model = create_test_model();
        let mut task = create_test_task(&make_uuid(3002), "user-a", now);
        task.conversation_id = Some("different-token".to_string());
        model.tasks.insert(task.task_id, task.clone());
        model.conversations.insert(
            conversation_id,
            create_test_conversation_metadata(conversation_id, "Conversation"),
        );

        app.update(|ctx| {
            let entries = model.get_entries(&all_owner_filters(), ctx);

            assert_eq!(entries.len(), 2);
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.id == AgentConversationEntryId::AmbientRun(task.task_id))
            );
            assert!(entries.iter().any(|entry| {
                entry.id == AgentConversationEntryId::Conversation(conversation_id)
            }));
        });
    });
}

/// Helper: build a task with the given harness on its config snapshot.
///
/// `harness` semantics:
/// - `None`            → leaves `agent_config_snapshot = None` (stub task).
/// - `Some(None)`      → `agent_config_snapshot = Some { harness: None }`.
/// - `Some(Some(h))`   → `agent_config_snapshot = Some { harness: Some(h) }`.
fn task_with_harness(
    task_id_index: usize,
    creator_uid: &str,
    harness: Option<Option<Harness>>,
) -> AmbientAgentTask {
    let mut task = create_test_task(&make_uuid(task_id_index), creator_uid, Utc::now());
    match harness {
        None => task.agent_config_snapshot = None,
        Some(None) => {
            task.agent_config_snapshot = Some(AgentConfigSnapshot {
                harness: None,
                ..Default::default()
            });
        }
        Some(Some(h)) => {
            task.agent_config_snapshot = Some(AgentConfigSnapshot {
                harness: Some(HarnessConfig::from_harness_type(h)),
                ..Default::default()
            });
        }
    }
    task
}

#[test]
fn test_harness_filter_matches_only_selected_harness() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let mut model = create_test_model();

        let task_claude = task_with_harness(5100, "user-a", Some(Some(Harness::Claude)));
        let task_gemini = task_with_harness(5101, "user-a", Some(Some(Harness::Gemini)));
        // Snapshot present but no harness set → Some(Oz), matches Warp Agent.
        let task_oz_default = task_with_harness(5102, "user-a", Some(None));
        // No snapshot at all → None, matches only `All`.
        let task_no_snapshot = task_with_harness(5103, "user-a", None);

        for t in [
            &task_claude,
            &task_gemini,
            &task_oz_default,
            &task_no_snapshot,
        ] {
            model.tasks.insert(t.task_id, t.clone());
        }

        // Local conversation: effectively Warp Agent.
        let conv_id = AIConversationId::new();
        model.conversations.insert(
            conv_id,
            create_test_conversation_metadata(conv_id, "Local conv"),
        );

        app.update(|ctx| {
            let items_for = |filter: HarnessFilter| -> Vec<String> {
                model
                    .get_entries(
                        &AgentManagementFilters {
                            owners: OwnerFilter::All,
                            harness: filter,
                            ..Default::default()
                        },
                        ctx,
                    )
                    .into_iter()
                    .map(|entry| match entry.id {
                        AgentConversationEntryId::AmbientRun(task_id) => format!("task:{task_id}"),
                        AgentConversationEntryId::Conversation(conversation_id) => {
                            format!("conversation:{conversation_id}")
                        }
                    })
                    .collect()
            };

            // All → everything (incl. the unknown-harness stub task).
            assert_eq!(items_for(HarnessFilter::All).len(), 5);

            // Claude → only the claude task.
            let claude_items = items_for(HarnessFilter::Specific(Harness::Claude));
            assert_eq!(claude_items, vec![format!("task:{}", task_claude.task_id)]);

            // Gemini → only the gemini task.
            let gemini_items = items_for(HarnessFilter::Specific(Harness::Gemini));
            assert_eq!(gemini_items, vec![format!("task:{}", task_gemini.task_id)]);

            // Warp Agent / Oz → default-snapshot task and local conversation.
            // The stub task with no snapshot resolves to `harness() == None` and
            // is deliberately excluded from any specific-harness filter.
            let oz_items = items_for(HarnessFilter::Specific(Harness::Oz));
            assert_eq!(
                oz_items.len(),
                2,
                "expected 2 ZapNG Agent matches, got {oz_items:?}"
            );
            assert!(oz_items.contains(&format!("task:{}", task_oz_default.task_id)));
            assert!(oz_items.contains(&format!("conversation:{conv_id}")));
            assert!(
                !oz_items.contains(&format!("task:{}", task_no_snapshot.task_id)),
                "stub task with no snapshot should not match the ZapNG Agent filter"
            );
        });
    });
}

#[test]
fn test_harness_filter_is_filtering_and_reset() {
    // Default is All → not filtering, and after toggling reset_all_but_owner returns to default.
    let mut filters = AgentManagementFilters::default();
    assert!(!filters.is_filtering());

    filters.harness = HarnessFilter::Specific(Harness::Claude);
    assert!(
        filters.is_filtering(),
        "harness != All should report filtering"
    );

    filters.reset_all_but_owner();
    assert_eq!(filters.harness, HarnessFilter::default());
    assert!(!filters.is_filtering());
}

#[test]
fn test_get_or_async_fetch_task_data_returns_cached_task() {
    App::test((), |mut app| async move {
        let now = Utc::now();
        let task = create_test_task(&make_uuid(7000), "user-a", now);
        let task_id = task.task_id;

        let model_handle = app.add_singleton_model(|_| {
            let mut model = create_test_model();
            model.tasks.insert(task_id, task.clone());
            model
        });

        let result = model_handle.update(&mut app, |model, _| {
            model.get_or_async_fetch_task_data(&task_id)
        });

        assert!(result.is_some(), "cached task should be returned");
    });
}

#[test]
fn test_get_or_async_fetch_task_data_does_not_fetch_missing_task() {
    App::test((), |mut app| async move {
        let task_id: AmbientAgentTaskId = make_uuid(7001).parse().unwrap();
        let model_handle = app.add_singleton_model(|_| create_test_model());

        let result = model_handle.update(&mut app, |model, _| {
            model.get_or_async_fetch_task_data(&task_id)
        });

        assert!(result.is_none());
    });
}

#[test]
fn test_agent_management_filters_serde_backwards_compat() {
    // Persisted state from older clients has no `harness` key → deserializes to All.
    let legacy = r#"{
        "owners": "PersonalOnly",
        "status": "All",
        "source": "All",
        "created_on": "All",
        "creator": "All",
        "artifact": "All"
    }"#;
    let decoded: AgentManagementFilters =
        serde_json::from_str(legacy).expect("legacy payload without harness must deserialize");
    assert_eq!(decoded.harness, HarnessFilter::All);

    // Round trip a Specific(Claude) value.
    let original = AgentManagementFilters {
        harness: HarnessFilter::Specific(Harness::Claude),
        ..Default::default()
    };
    let encoded = serde_json::to_string(&original).unwrap();
    assert!(
        encoded.contains("\"harness\":\"claude\""),
        "expected serialized form to contain \"harness\":\"claude\", got {encoded}"
    );
    let decoded: AgentManagementFilters = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, original);

    // Unknown harness strings deserialize to All (forward compat).
    let forward = r#"{
        "owners": "PersonalOnly",
        "status": "All",
        "source": "All",
        "created_on": "All",
        "creator": "All",
        "artifact": "All",
        "harness": "some-future-harness"
    }"#;
    let decoded: AgentManagementFilters = serde_json::from_str(forward).unwrap();
    assert_eq!(decoded.harness, HarnessFilter::All);
}

#[test]
fn test_resolve_open_action_opens_active_ambient_session() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let now = Utc::now();
        let session_id = make_uuid(8201);
        let mut task = create_test_task(&make_uuid(8202), "user-a", now);
        task.state = AmbientAgentTaskState::InProgress;
        task.session_id = Some(session_id.clone());
        task.session_link = Some("https://example.com/session".to_string());
        task.is_sandbox_running = true;
        let task_id = task.task_id;

        app.add_singleton_model(|_| {
            let mut model = create_test_model();
            model.tasks.insert(task_id, task);
            model
        });

        app.update(|ctx| {
            let action = AgentConversationsModel::resolve_open_action(
                AgentConversationNavigationSubject::Entry(AgentConversationEntryId::AmbientRun(
                    task_id,
                )),
                None,
                ctx,
            );

            assert!(matches!(
                action,
                Some(WorkspaceAction::OpenAmbientAgentSession {
                    task_id: resolved_task_id,
                }) if resolved_task_id == task_id
            ));
        });
    });
}

#[test]
fn test_resolve_open_action_handles_server_token_subject_without_entry() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);
        app.add_singleton_model(|_| create_test_model());

        let server_token = ServerConversationToken::new("server-token-subject".to_string());
        app.update(|ctx| {
            let action = AgentConversationsModel::resolve_open_action(
                AgentConversationNavigationSubject::ServerToken(server_token.clone()),
                None,
                ctx,
            );

            assert!(matches!(
                action,
                Some(WorkspaceAction::OpenConversationTranscriptViewer {
                    conversation_id,
                    ambient_agent_task_id: None,
                }) if conversation_id == server_token
            ));
        });
    });
}

#[test]
fn test_resolve_open_action_opens_completed_cloud_task_by_server_token() {
    App::test((), |mut app| async move {
        add_entry_projection_test_models(&mut app);

        let token = "completed-cloud-task-token";
        let mut task = create_test_task(&make_uuid(8204), "user-a", Utc::now());
        task.state = AmbientAgentTaskState::Succeeded;
        task.conversation_id = Some(token.to_string());
        task.session_id = None;
        task.session_link = None;
        let task_id = task.task_id;

        app.add_singleton_model(|_| {
            let mut model = create_test_model();
            model.tasks.insert(task_id, task);
            model
        });

        app.update(|ctx| {
            let action = AgentConversationsModel::resolve_open_action(
                AgentConversationNavigationSubject::Entry(AgentConversationEntryId::AmbientRun(
                    task_id,
                )),
                None,
                ctx,
            );

            assert!(matches!(
                action,
                Some(WorkspaceAction::OpenConversationTranscriptViewer {
                    conversation_id,
                    ambient_agent_task_id: Some(resolved_task_id),
                }) if conversation_id.as_str() == token && resolved_task_id == task_id
            ));
        });
    });
}
