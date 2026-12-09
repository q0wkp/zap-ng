use warpui::{App, AppContext};

use super::*;
use crate::ai::agent_harness::{AgentHarnessChoice, AgentHarnessModel};
use crate::ai::blocklist::BlocklistAIHistoryModel;
use crate::test_util::terminal::{add_window_with_terminal, initialize_app_for_terminal_view};

fn initialize_app(app: &mut App) {
    initialize_app_for_terminal_view(app);
    let global_resource_handles = crate::GlobalResourceHandles::mock(app);
    app.add_singleton_model(|_| crate::GlobalResourceHandlesProvider::new(global_resource_handles));
}

fn conversation_output(ctx: &AppContext, conversation_id: AIConversationId) -> String {
    BlocklistAIHistoryModel::as_ref(ctx)
        .conversation(&conversation_id)
        .and_then(|conversation| conversation.latest_exchange())
        .map(|exchange| exchange.format_output_for_copy(None))
        .unwrap_or_default()
}

#[test]
fn a_start_fired_inside_the_pane_update_waits_for_the_pane() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.bind_native_prompt_conversation(None, ctx)
            })
        });

        // A steered or queued prompt is dispatched from inside the terminal view's update. The
        // framework takes the view out of its window for the update, so the pane cannot be
        // resolved then even though it is alive.
        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                assert!(
                    controller.resolve_terminal_view(ctx).is_none(),
                    "the pane should not resolve while it is being updated"
                );
                controller.start_external_harness(
                    conversation_id,
                    Harness::Claude,
                    Some(Harness::Oz),
                    "a prompt fired from the pane update".to_owned(),
                    None,
                    std::path::PathBuf::from("/repo"),
                    true,
                    ctx,
                );
            });
        });

        terminal.read(&app, |terminal, ctx| {
            terminal.ai_controller().read(ctx, |controller, _| {
                let pending = controller
                    .pending_harness_starts
                    .get(&conversation_id)
                    .expect("the start should wait for the pane update to return");
                assert!(pending.waiting_for_pane);
                assert_eq!(pending.prompt, "a prompt fired from the pane update");
            });
        });
        assert!(
            !app.read(|ctx| conversation_output(ctx, conversation_id))
                .contains("Could not start Claude Code"),
            "the live pane must not be reported as gone"
        );
    });
}

#[test]
fn a_failed_start_is_shown_and_leaves_the_conversation_on_its_agent() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.bind_native_prompt_conversation(None, ctx)
            })
        });
        let input = terminal.read(&app, |terminal, _| terminal.input().clone());

        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                    model.select(conversation_id, AgentHarnessChoice::Claude, ctx);
                });
                controller.handle_harness_start_failure(
                    conversation_id,
                    Harness::Claude,
                    Some(Harness::Oz),
                    "the prompt the user typed",
                    "the adapter is missing",
                    ctx,
                );
            });
        });

        let output = app.read(|ctx| conversation_output(ctx, conversation_id));
        assert!(
            output.contains("Could not start Claude Code"),
            "the failure is not in the conversation: {output}"
        );
        assert!(output.contains("the adapter is missing"), "{output}");
        assert!(output.contains("ZapNG Agent"), "{output}");

        app.read(|ctx| {
            let state = AgentHarnessModel::as_ref(ctx)
                .state_if_initialized(conversation_id)
                .expect("selection state");
            assert_eq!(state.current(), Some(Harness::Oz));
            assert_eq!(state.pending(), None);
            assert_eq!(state.running(), None);
        });

        let buffer = input.read(&app, |input, ctx| input.buffer_text(ctx).to_owned());
        assert_eq!(buffer, "the prompt the user typed");
    });
}

#[test]
fn a_run_that_fails_after_start_is_shown_and_restores_the_prompt() {
    use crate::test_util::assert_eventually;

    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.bind_native_prompt_conversation(None, ctx)
            })
        });
        let input = terminal.read(&app, |terminal, _| terminal.input().clone());
        let terminal_view = terminal.clone();

        app.update(|ctx| {
            AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                model.select(conversation_id, AgentHarnessChoice::Claude, ctx);
                model
                    .start_run(
                        conversation_id,
                        Harness::Claude,
                        Some(Harness::Oz),
                        "a prompt that cannot be sent".to_owned(),
                        None,
                        std::path::PathBuf::from("/nonexistent-zapng-test-working-dir"),
                        terminal_view.clone(),
                        ctx,
                    )
                    .expect("the driver should be created before the run fails");
            });
        });

        assert_eventually!(
            app.read(|ctx| conversation_output(ctx, conversation_id))
                .contains("Could not start Claude Code"),
            "the asynchronous start failure is not in the conversation"
        );

        app.read(|ctx| {
            let state = AgentHarnessModel::as_ref(ctx)
                .state_if_initialized(conversation_id)
                .expect("selection state");
            assert_eq!(state.current(), Some(Harness::Oz));
            assert_eq!(state.pending(), None);
            assert_eq!(state.running(), None);
        });
        let buffer = input.read(&app, |input, ctx| input.buffer_text(ctx).to_owned());
        assert_eq!(buffer, "a prompt that cannot be sent");
    });
}

#[test]
fn a_compaction_failure_is_a_notice_in_the_conversation() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.bind_native_prompt_conversation(None, ctx)
            })
        });

        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.show_compaction_unavailable(
                    conversation_id,
                    "no model provider is configured",
                    ctx,
                );
            });
        });

        let output = app.read(|ctx| conversation_output(ctx, conversation_id));
        assert!(
            output.contains(
                "ZapNG's own agent could not compact this conversation (no model provider is \
                 configured)"
            ),
            "{output}"
        );
        app.read(|ctx| {
            let conversation = BlocklistAIHistoryModel::as_ref(ctx)
                .conversation(&conversation_id)
                .expect("conversation");
            let exchange = conversation.latest_exchange().expect("notice exchange");
            assert!(
                exchange.input.is_empty(),
                "the notice must not become a user query"
            );
        });
    });
}

#[test]
fn the_pane_is_found_by_its_terminal_model_when_the_stored_handle_is_stale() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let terminal_id = terminal.id();
        let terminal_model = terminal.read(&app, |terminal, _| terminal.model.clone());

        // A stale handle names a view id that no longer exists, and the window it was created
        // in need not be the one the view is in now. The pane's terminal model still identifies
        // the live view.
        let found = app.update(|ctx| {
            BlocklistAIController::find_terminal_view_by_model(
                ctx,
                EntityId::new(),
                &terminal_model,
            )
        });
        assert_eq!(
            found.map(|view| view.id()),
            Some(terminal_id),
            "the pane should be found from its terminal model"
        );
    });
}

#[test]
fn switching_away_closes_the_running_external_prompt_sink() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.bind_native_prompt_conversation(None, ctx)
            })
        });
        let (sender, receiver) = async_channel::unbounded();

        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.set_external_harness_prompt_sink(sender);
                AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                    model.note_run_started(conversation_id, Harness::Claude, ctx);
                });
                controller.end_running_external_run_for_switch(
                    conversation_id,
                    Harness::Claude,
                    ctx,
                );
            });
        });

        assert!(
            receiver.is_closed(),
            "the previous run must stop taking prompts"
        );
        app.read(|ctx| {
            let state = AgentHarnessModel::as_ref(ctx)
                .state_if_initialized(conversation_id)
                .expect("selection state");
            assert_eq!(state.running(), None);
        });
    });
}

#[test]
fn a_prompt_waits_until_its_compaction_stream_ends() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.bind_native_prompt_conversation(None, ctx)
            })
        });
        let summary_stream = ResponseStreamId::new_local();
        let another_stream = ResponseStreamId::new_local();

        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.pending_harness_starts.insert(
                    conversation_id,
                    PendingHarnessStart {
                        harness: Harness::Claude,
                        previous: Some(Harness::Oz),
                        prompt: "the held prompt".to_owned(),
                        working_dir: std::path::PathBuf::from("/repo"),
                        is_queued_prompt: false,
                        summary_stream_id: Some(summary_stream.clone()),
                        completed_compactions_before: 0,
                        handover: None,
                        waiting_for_pane: false,
                    },
                );
                // A stream that is not the summary must not release the start.
                controller.resume_pending_harness_start(
                    conversation_id,
                    &another_stream,
                    false,
                    ctx,
                );
                let pending = controller
                    .pending_harness_starts
                    .get(&conversation_id)
                    .expect("the start is still waiting");
                assert_eq!(pending.prompt, "the held prompt");
            });
        });

        app.read(|ctx| {
            let conversation = BlocklistAIHistoryModel::as_ref(ctx)
                .conversation(&conversation_id)
                .expect("conversation");
            assert_eq!(conversation.exchange_count(), 0);
        });
    });
}

#[test]
fn switching_back_to_oz_after_an_external_turn_dispatches_the_prompt_natively() {
    use warp_multi_agent_api::response_event::{StreamFinished, stream_finished};

    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                // A harness run is started as the conversation's first prompt: the driver binds
                // the native conversation while it starts up.
                controller.bind_native_prompt_conversation(None, ctx)
            })
        });
        let (sender, receiver) = async_channel::unbounded();

        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.set_external_harness_prompt_sink(sender);
                assert!(
                    QueuedQueryModel::as_ref(ctx).is_dispatch_blocked(conversation_id),
                    "the run binds the conversation while it starts, beginning the barrier"
                );
                let turn = controller
                    .begin_external_harness_turn(conversation_id, None, ctx)
                    .expect("the external turn opens");
                controller.apply_external_harness_event(
                    &turn.stream_id,
                    warp_multi_agent_api::ResponseEvent {
                        r#type: Some(warp_multi_agent_api::response_event::Type::Finished(
                            StreamFinished {
                                reason: Some(stream_finished::Reason::Done(
                                    stream_finished::Done {},
                                )),
                                ..Default::default()
                            },
                        )),
                    },
                    ctx,
                );
                AgentHarnessModel::handle(ctx).update(ctx, |model, ctx| {
                    model.note_run_started(conversation_id, Harness::Claude, ctx);
                    model.select(conversation_id, AgentHarnessChoice::Oz, ctx);
                });
                assert!(
                    !QueuedQueryModel::as_ref(ctx).is_dispatch_blocked(conversation_id),
                    "an external run must not hold the native startup barrier: the input layer \
                     would queue the switch prompt instead of sending it"
                );
                controller.send_user_query_in_conversation(
                    "back to the native agent".to_owned(),
                    conversation_id,
                    None,
                    ctx,
                );
            });
        });

        assert!(
            receiver.is_closed(),
            "the previous external run must not keep taking the prompt"
        );
        app.read(|ctx| {
            let state = AgentHarnessModel::as_ref(ctx)
                .state_if_initialized(conversation_id)
                .expect("selection state");
            assert_eq!(state.current(), Some(Harness::Oz));
            assert_eq!(state.pending(), None);
            assert_eq!(state.running(), None);
            assert!(
                QueuedQueryModel::as_ref(ctx)
                    .queue(conversation_id)
                    .is_empty(),
                "the prompt must not wait behind an external run"
            );
            let conversation = BlocklistAIHistoryModel::as_ref(ctx)
                .conversation(&conversation_id)
                .expect("conversation");
            assert_eq!(conversation.driver(), ConversationDriver::Native);
        });
    });
}

#[test]
fn a_harness_host_command_is_not_a_user_long_running_command() {
    use std::sync::atomic::AtomicBool;

    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        terminal.update(&mut app, |terminal, _| {
            let mut model = terminal.model.lock();
            let block = model.block_list_mut().active_block_mut();
            block.start();
            block.set_was_long_running(AtomicBool::new(true));
        });

        let running = {
            let model = terminal.read(&app, |terminal, _| terminal.model.clone());
            get_running_command(&model.lock()).map(|command| command.command)
        };
        assert_eq!(
            running.as_deref(),
            Some(""),
            "a command the person runs is still a long-running command"
        );

        terminal.update(&mut app, |terminal, _| {
            terminal
                .model
                .lock()
                .block_list_mut()
                .active_block_mut()
                .mark_as_agent_view_host_command();
        });

        let running = {
            let model = terminal.read(&app, |terminal, _| terminal.model.clone());
            get_running_command(&model.lock()).map(|command| command.command)
        };
        assert_eq!(
            running, None,
            "the harness host command must not capture the conversation's next prompt"
        );
    });
}
