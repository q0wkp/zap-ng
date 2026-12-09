use warp_features::FeatureFlag;
use warpui::{App, AppContext};

use super::super::FollowUpTrigger;
use super::*;
use crate::ai::agent::AIAgentInput;
use crate::ai::agent::conversation::ConversationStatus;
use crate::ai::blocklist::agent_view::AgentViewEntryOrigin;
use crate::ai::blocklist::block::FinishReason;
use crate::ai::blocklist::{
    BlocklistAIHistoryModel, QueuedQuery, QueuedQueryModel, QueuedQueryOrigin,
};
use crate::test_util::terminal::{add_window_with_terminal, initialize_app_for_terminal_view};
use crate::{GlobalResourceHandles, GlobalResourceHandlesProvider};

fn initialize_app(app: &mut App) {
    initialize_app_for_terminal_view(app);
    let handles = GlobalResourceHandles::mock(app);
    app.add_singleton_model(|_| GlobalResourceHandlesProvider::new(handles));
}

/// The text of every `UserQuery` input across `id`'s root-task exchanges, in the order they
/// were appended to history.
fn user_queries_in_order(history: &BlocklistAIHistoryModel, id: AIConversationId) -> Vec<String> {
    history
        .conversation(&id)
        .unwrap()
        .root_task_exchanges()
        .flat_map(|exchange| exchange.input.iter())
        .filter_map(|input| match input {
            AIAgentInput::UserQuery { query, .. } => Some(query.to_owned()),
            _ => None,
        })
        .collect()
}

fn queue_texts(app: &AppContext, id: AIConversationId) -> Vec<String> {
    QueuedQueryModel::as_ref(app)
        .queue(id)
        .iter()
        .map(|row| row.text().to_owned())
        .collect()
}

/// Settles the response streams of `id`'s current request and marks the conversation finished,
/// as the end of a turn does.
fn settle_request(
    controller: &warpui::ModelHandle<BlocklistAIController>,
    app: &mut App,
    id: AIConversationId,
) {
    controller.update(app, |controller, ctx| {
        for stream in controller
            .in_flight_response_streams
            .stream_ids_for_conversation(id, ctx)
        {
            controller
                .in_flight_response_streams
                .cleanup_stream(&stream);
        }
    });
    BlocklistAIHistoryModel::handle(app).update(app, |history, _| {
        history
            .conversation_mut(&id)
            .unwrap()
            .set_status_for_test(ConversationStatus::Success);
    });
}

fn local_prompt(text: &str) -> QueuedQuery {
    QueuedQuery::new(text.to_owned(), QueuedQueryOrigin::QueueSlashCommand)
}

#[test]
fn startup_queue_holds_local_prompts_until_the_initial_prompt_is_sent() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let _agent_view = FeatureFlag::AgentView.override_enabled(true);
        let terminal = add_window_with_terminal(&mut app, None);
        let controller = terminal.read(&app, |terminal, _| terminal.ai_controller().clone());
        let id = controller.update(&mut app, |controller, ctx| {
            let id = controller.bind_native_prompt_conversation(None, ctx);
            QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
                queue.append(id, local_prompt("prompt2"), ctx);
                queue.append(id, local_prompt("prompt3"), ctx);
            });
            assert!(QueuedQueryModel::as_ref(ctx).is_dispatch_blocked(id));
            assert_eq!(queue_texts(ctx, id), ["prompt2", "prompt3"]);
            id
        });
        terminal.update(&mut app, |terminal, ctx| {
            terminal.enter_agent_view(None, Some(id), AgentViewEntryOrigin::Cli, ctx);
        });

        // Sending the initial prompt releases the startup barrier, but does not flush the rows
        // behind it: they go out one at a time at the turn's next request boundary (or when it
        // finishes), never in the middle of the initial request.
        controller.update(&mut app, |controller, ctx| {
            controller.send_user_query_in_conversation("prompt1".into(), id, None, ctx);
            assert!(!QueuedQueryModel::as_ref(ctx).is_dispatch_blocked(id));
            assert_eq!(queue_texts(ctx, id), ["prompt2", "prompt3"]);
            controller.dispatch_queued_warp_agent_prompt(id, None, ctx);
            assert_eq!(queue_texts(ctx, id), ["prompt2", "prompt3"]);
        });
        BlocklistAIHistoryModel::handle(&app).read(&app, |history, _| {
            assert_eq!(user_queries_in_order(history, id), ["prompt1"]);
        });

        // The turn finishing drains the head only; the rest waits for the next one.
        settle_request(&controller, &mut app, id);
        terminal.update(&mut app, |terminal, ctx| {
            terminal.drain_queued_prompts(id, FinishReason::Complete, ctx);
        });
        BlocklistAIHistoryModel::handle(&app).read(&app, |history, _| {
            assert_eq!(user_queries_in_order(history, id), ["prompt1", "prompt2"]);
        });
        QueuedQueryModel::handle(&app).read(&app, |queue, _| {
            assert_eq!(
                queue
                    .queue(id)
                    .iter()
                    .map(QueuedQuery::text)
                    .collect::<Vec<_>>(),
                ["prompt3"]
            );
        });
    });
}

#[test]
fn explicit_dispatch_targets_that_row_not_the_head() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let _agent_view = FeatureFlag::AgentView.override_enabled(true);
        let terminal = add_window_with_terminal(&mut app, None);
        let controller = terminal.read(&app, |terminal, _| terminal.ai_controller().clone());
        let (id, second_row_id) = controller.update(&mut app, |controller, ctx| {
            let id = controller.bind_native_prompt_conversation(None, ctx);
            QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
                queue.append(id, local_prompt("prompt2"), ctx);
                queue.append(id, local_prompt("prompt3"), ctx);
            });
            let second_row_id = QueuedQueryModel::as_ref(ctx).queue(id)[1].id();
            (id, second_row_id)
        });
        terminal.update(&mut app, |terminal, ctx| {
            terminal.enter_agent_view(None, Some(id), AgentViewEntryOrigin::Cli, ctx);
        });

        controller.update(&mut app, |controller, ctx| {
            controller.send_user_query_in_conversation("prompt1".into(), id, None, ctx);
            let streams = controller
                .in_flight_response_streams
                .stream_ids_for_conversation(id, ctx);
            controller.dispatch_queued_warp_agent_prompt(id, Some(second_row_id), ctx);
            assert_ne!(
                controller
                    .in_flight_response_streams
                    .stream_ids_for_conversation(id, ctx),
                streams,
                "an explicitly targeted row may start its own stream"
            );
        });

        QueuedQueryModel::handle(&app).read(&app, |queue, _| {
            assert_eq!(
                queue
                    .queue(id)
                    .iter()
                    .map(QueuedQuery::text)
                    .collect::<Vec<_>>(),
                ["prompt2"],
                "the targeted row should be dispatched and removed; the head stays queued"
            );
        });
        BlocklistAIHistoryModel::handle(&app).read(&app, |history, _| {
            assert_eq!(user_queries_in_order(history, id), ["prompt1", "prompt3"]);
        });
    });
}

#[test]
fn unbind_drops_queued_prompts_and_releases_the_barrier() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                let id = controller.bind_native_prompt_conversation(None, ctx);
                QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
                    queue.append(id, local_prompt("pending"), ctx);
                });
                assert!(QueuedQueryModel::as_ref(ctx).is_dispatch_blocked(id));

                controller.unbind_native_prompt_conversation(ctx);

                assert_eq!(controller.native_prompt_conversation_id(), None);
                assert!(!QueuedQueryModel::as_ref(ctx).is_dispatch_blocked(id));
                assert!(!QueuedQueryModel::as_ref(ctx).has_queue(id));
                assert!(!QueuedQueryModel::as_ref(ctx).has_pending_native_injections(id));
                assert_eq!(
                    BlocklistAIHistoryModel::as_ref(ctx)
                        .conversation(&id)
                        .unwrap()
                        .exchange_count(),
                    0
                );
            });
        });
    });
}

#[test]
fn initial_prompt_uses_the_bound_conversation_without_agent_view() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let _agent_view = FeatureFlag::AgentView.override_enabled(false);
        let terminal = add_window_with_terminal(&mut app, None);
        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                let id = controller.bind_native_prompt_conversation(None, ctx);
                QueuedQueryModel::handle(ctx).update(ctx, |queue, ctx| {
                    queue.append(id, local_prompt("followup"), ctx);
                });
                controller.send_user_query_in_conversation("prompt1".into(), id, None, ctx);
                let streams = controller
                    .in_flight_response_streams
                    .stream_ids_for_conversation(id, ctx);
                assert_eq!(streams.len(), 1);
                // Automatic dispatch right after the initial send must not start a second
                // stream: the queued follow-up waits for the turn's next boundary.
                controller.dispatch_queued_warp_agent_prompt(id, None, ctx);
                assert_eq!(
                    controller
                        .in_flight_response_streams
                        .stream_ids_for_conversation(id, ctx),
                    streams
                );
                assert_eq!(
                    BlocklistAIHistoryModel::as_ref(ctx)
                        .conversation(&id)
                        .unwrap()
                        .exchange_count(),
                    1
                );
                assert!(!QueuedQueryModel::as_ref(ctx).is_dispatch_blocked(id));
                assert_eq!(QueuedQueryModel::as_ref(ctx).queue(id).len(), 1);
            });
        });
    });
}

#[test]
fn local_steering_uses_one_row_per_natural_tool_request() {
    use ai::agent::action_result::{AIAgentActionResultType, RequestCommandOutputResult};
    use warp_terminal::model::BlockId;

    use crate::ai::agent::AIAgentActionResult;
    use crate::ai::blocklist::PendingAttachment;

    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let controller = terminal.read(&app, |view, _| view.ai_controller().clone());
        let id = controller.update(&mut app, |controller, ctx| {
            let id = BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
                history.start_new_conversation(terminal.id(), false, false, ctx)
            });
            controller.send_user_query_in_conversation("initial".into(), id, None, ctx);
            controller.context_model.update(ctx, |context, ctx| {
                context.append_pending_attachments(
                    vec![PendingAttachment::Image(crate::ai::agent::ImageContext {
                        data: "draft".into(),
                        file_name: "draft.png".into(),
                        mime_type: "image/png".into(),
                        is_figma: false,
                    })],
                    ctx,
                );
            });
            id
        });
        QueuedQueryModel::handle(&app).update(&mut app, |queue, ctx| {
            queue.append(
                id,
                QueuedQuery::new(
                    "after response".into(),
                    QueuedQueryOrigin::QueueSlashCommand,
                ),
                ctx,
            );
            for prompt in ["first correction", "second correction"] {
                queue.append(
                    id,
                    QueuedQuery::new(prompt.into(), QueuedQueryOrigin::LocalSteering),
                    ctx,
                );
            }
        });
        controller.update(&mut app, |controller, ctx| {
            for stream in controller
                .in_flight_response_streams
                .stream_ids_for_conversation(id, ctx)
            {
                controller
                    .in_flight_response_streams
                    .cleanup_stream(&stream);
            }
            let task_id = BlocklistAIHistoryModel::as_ref(ctx)
                .conversation(&id)
                .unwrap()
                .get_root_task_id()
                .clone();
            controller.action_model.update(ctx, |actions, ctx| {
                actions.apply_finished_action_result(
                    id,
                    AIAgentActionResult {
                        id: "command".to_owned().into(),
                        task_id,
                        result: AIAgentActionResultType::RequestCommandOutput(
                            RequestCommandOutputResult::Completed {
                                command: "ls".into(),
                                block_id: BlockId::new(),
                                output: "files".into(),
                                exit_code: 0.into(),
                                start_ts: None,
                                completed_ts: None,
                            },
                        ),
                    },
                    ctx,
                );
            });
            controller.send_follow_up_for_conversation(id, FollowUpTrigger::Auto, ctx);
        });
        BlocklistAIHistoryModel::handle(&app).read(&app, |history, _| {
            assert_eq!(
                user_queries_in_order(history, id),
                ["initial", "first correction"]
            );
        });
        QueuedQueryModel::handle(&app).read(&app, |queue, _| {
            assert_eq!(
                queue
                    .queue(id)
                    .iter()
                    .map(QueuedQuery::text)
                    .collect::<Vec<_>>(),
                ["after response", "second correction"]
            );
        });
        controller.read(&app, |controller, ctx| {
            assert_eq!(
                controller
                    .context_model
                    .as_ref(ctx)
                    .pending_attachments()
                    .len(),
                1
            );
        });
    });
}

#[test]
fn local_steering_row_filed_while_idle_dispatches_only_from_a_clean_idle_state() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let controller = terminal.read(&app, |view, _| view.ai_controller().clone());
        let (id, task_id, streams) = controller.update(&mut app, |controller, ctx| {
            let id = BlocklistAIHistoryModel::handle(ctx).update(ctx, |history, ctx| {
                history.start_new_conversation(terminal.id(), false, false, ctx)
            });
            controller.send_user_query_in_conversation("initial".into(), id, None, ctx);
            let task_id = BlocklistAIHistoryModel::as_ref(ctx)
                .conversation(&id)
                .unwrap()
                .get_root_task_id()
                .clone();
            let streams = controller
                .in_flight_response_streams
                .stream_ids_for_conversation(id, ctx);
            (id, task_id, streams)
        });
        let file_steering_row = |app: &mut App| {
            QueuedQueryModel::handle(app).update(app, |queue, ctx| {
                if let Some(row) = queue.pop_front(id, ctx) {
                    queue.append(id, row, ctx);
                } else {
                    queue.append(
                        id,
                        QueuedQuery::new("correction".into(), QueuedQueryOrigin::LocalSteering),
                        ctx,
                    );
                }
            });
        };
        // Mid-turn with a live stream: the row waits for a request boundary.
        file_steering_row(&mut app);
        controller.update(&mut app, |controller, ctx| {
            assert_eq!(
                controller
                    .in_flight_response_streams
                    .stream_ids_for_conversation(id, ctx),
                streams
            );
            assert_eq!(QueuedQueryModel::as_ref(ctx).queue(id).len(), 1);
            for stream in &streams {
                controller.in_flight_response_streams.cleanup_stream(stream);
            }
        });
        for status in [
            ConversationStatus::InProgress,
            ConversationStatus::Error,
            ConversationStatus::TransientError,
            ConversationStatus::Cancelled,
        ] {
            BlocklistAIHistoryModel::handle(&app).update(&mut app, |history, _| {
                history
                    .conversation_mut(&id)
                    .unwrap()
                    .set_status_for_test(status)
            });
            file_steering_row(&mut app);
            QueuedQueryModel::handle(&app).read(&app, |queue, _| {
                assert_eq!(queue.queue(id).len(), 1);
            });
        }
        controller.update(&mut app, |controller, ctx| {
            assert!(
                controller
                    .steer_head_prompt_for_request(id, &task_id, true, ctx)
                    .is_none()
            );
        });
        BlocklistAIHistoryModel::handle(&app).update(&mut app, |history, _| {
            history
                .conversation_mut(&id)
                .unwrap()
                .set_status_for_test(ConversationStatus::Success)
        });
        file_steering_row(&mut app);
        QueuedQueryModel::handle(&app).read(&app, |queue, _| {
            assert!(!queue.has_queue(id));
        });
        BlocklistAIHistoryModel::handle(&app).read(&app, |history, _| {
            assert_eq!(
                user_queries_in_order(history, id),
                ["initial", "correction"]
            );
        });
    });
}
