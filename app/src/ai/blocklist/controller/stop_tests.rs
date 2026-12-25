// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warpui::App;

use super::*;
use crate::test_util::terminal::{add_window_with_terminal, initialize_app_for_terminal_view};

fn initialize_app(app: &mut App) {
    initialize_app_for_terminal_view(app);
    let global_resource_handles = crate::GlobalResourceHandles::mock(app);
    app.add_singleton_model(|_| crate::GlobalResourceHandlesProvider::new(global_resource_handles));
}

fn held_request(conversation_id: AIConversationId) -> PendingByopRequest {
    PendingByopRequest {
        request_input: RequestInput {
            conversation_id,
            input_messages: Vec::new(),
            working_directory: None,
            model_id: LLMId::from("test-model"),
            coding_model_id: LLMId::from("test-model"),
            cli_agent_model_id: LLMId::from("test-model"),
            computer_use_model_id: LLMId::from("test-model"),
            shared_session_response_initiator: None,
            request_start_ts: Local::now(),
            supported_tools_override: None,
        },
        query_metadata: None,
        default_to_follow_up_on_success: false,
        recovery: RecoveryBudget::fresh(),
        is_queued_prompt: false,
    }
}

#[test]
fn stopping_a_conversation_drops_the_prompt_held_for_its_tool_calls() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                let conversation_id = controller.bind_native_prompt_conversation(None, ctx);
                controller
                    .pending_byop_requests
                    .insert(conversation_id, held_request(conversation_id));

                controller.cancel_conversation_progress(
                    conversation_id,
                    CancellationReason::FollowUpSubmitted {
                        is_for_same_conversation: true,
                    },
                    ctx,
                );
                assert!(
                    controller
                        .pending_byop_requests
                        .contains_key(&conversation_id),
                    "a follow-up in the same conversation keeps the held prompt"
                );

                controller.cancel_conversation_progress(
                    conversation_id,
                    CancellationReason::ManuallyCancelled,
                    ctx,
                );
                assert!(
                    !controller
                        .pending_byop_requests
                        .contains_key(&conversation_id),
                    "a stopped conversation must not send the held prompt later"
                );
            });
        });
    });
}

fn cancelled_result(result: AIAgentActionResultType) -> AIAgentActionResult {
    AIAgentActionResult {
        id: ai_types::AIAgentActionId::from("call-1".to_owned()),
        task_id: TaskId::new("task-1".to_owned()),
        result,
    }
}

fn tool_result_of(message: &warp_multi_agent_api::Message) -> &message::ToolCallResult {
    match message.message.as_ref() {
        Some(message::Message::ToolCallResult(result)) => result,
        other => panic!("expected a tool call result, got {other:?}"),
    }
}

#[test]
fn a_declined_action_tells_the_model_that_the_user_declined_it() {
    use ai::agent::action_result::{RequestCommandOutputResult, RequestFileEditsResult};

    for result in [
        AIAgentActionResultType::RequestCommandOutput(
            RequestCommandOutputResult::CancelledBeforeExecution,
        ),
        AIAgentActionResultType::RequestFileEdits(RequestFileEditsResult::Cancelled),
    ] {
        let result = cancelled_result(result);

        let declined = BlocklistAIController::byop_action_result_message("req-1", &result, true);
        assert_eq!(
            declined.server_message_data,
            r#"{"status":"declined_by_user"}"#
        );
        assert_eq!(tool_result_of(&declined).tool_call_id, "call-1");
        assert!(tool_result_of(&declined).result.is_none());

        let cancelled = BlocklistAIController::byop_action_result_message("req-1", &result, false);
        let content: serde_json::Value =
            serde_json::from_str(&cancelled.server_message_data).unwrap();
        assert_eq!(content["status"], "cancelled", "{content}");
        assert!(
            !cancelled.server_message_data.contains("declined"),
            "a cancellation the user did not make must not read as a refusal: {content}"
        );
    }
}

#[test]
fn a_blacklisted_action_tells_the_model_that_it_is_forbidden() {
    use ai::agent::action_result::RequestCommandOutputResult;

    use crate::ai::blocklist::command_blacklist::{
        BLOCKED_INPUT_REASON, BLOCKED_INPUT_TOOL_RESULT,
    };

    let input = cancelled_result(AIAgentActionResultType::DeniedByHook {
        reason: BLOCKED_INPUT_REASON.to_owned(),
    });
    for declined_by_user in [false, true] {
        let message =
            BlocklistAIController::byop_action_result_message("req-1", &input, declined_by_user);
        assert_eq!(message.server_message_data, BLOCKED_INPUT_TOOL_RESULT);
        assert_eq!(
            message.server_message_data,
            r#"{"status":"permission_denied"}"#
        );
    }

    // A hook's own denial keeps its text.
    let hook = cancelled_result(AIAgentActionResultType::DeniedByHook {
        reason: "rm is not allowed here".to_owned(),
    });
    let message = BlocklistAIController::byop_action_result_message("req-1", &hook, false);
    assert!(
        message
            .server_message_data
            .contains("rm is not allowed here"),
        "{}",
        message.server_message_data
    );

    // A blocked command carries its result in the message, which the request builder writes
    // as `permission_denied` with the command.
    let command = cancelled_result(AIAgentActionResultType::RequestCommandOutput(
        RequestCommandOutputResult::Denylisted {
            command: "rm -rf /".to_owned(),
        },
    ));
    let message = BlocklistAIController::byop_action_result_message("req-1", &command, false);
    assert!(message.server_message_data.is_empty());
    let content: serde_json::Value = serde_json::from_str(
        &crate::ai::agent_providers::tools::serialize_result(tool_result_of(&message)),
    )
    .unwrap();
    assert_eq!(
        content,
        serde_json::json!({ "status": "permission_denied", "command": "rm -rf /" })
    );
}

#[test]
fn a_declined_action_with_a_result_of_its_own_keeps_it() {
    use ai::agent::action_result::SuggestPromptResult;

    let result = cancelled_result(AIAgentActionResultType::SuggestPrompt(
        SuggestPromptResult::Cancelled,
    ));
    let message = BlocklistAIController::byop_action_result_message("req-1", &result, true);
    assert!(tool_result_of(&message).result.is_some());
    assert!(message.server_message_data.is_empty());
}

#[test]
fn an_mcp_result_is_stored_with_the_text_the_model_gets() {
    use ai::agent::action_result::CallMCPToolResult;

    let result = cancelled_result(AIAgentActionResultType::CallMCPTool(
        CallMCPToolResult::Success {
            result: serde_json::from_value(serde_json::json!({
                "content": [{ "type": "text", "text": "Found one run." }],
            }))
            .expect("a valid MCP response"),
        },
    ));
    let message = BlocklistAIController::byop_action_result_message("req-1", &result, false);
    let stored = tool_result_of(&message);
    assert!(stored.result.is_some());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&message.server_message_data).unwrap(),
        serde_json::json!({
            "status": "ok",
            "content": [{ "type": "text", "text": "Found one run." }],
        })
    );
    assert_eq!(
        crate::ai::agent_providers::tools::stored_result_text(&message, stored),
        message.server_message_data
    );
}

#[test]
fn only_an_action_the_user_cancelled_is_remembered_as_declined() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let terminal = add_window_with_terminal(&mut app, None);
        let rejected = ai_types::AIAgentActionId::from("rejected".to_owned());
        let superseded = ai_types::AIAgentActionId::from("superseded".to_owned());

        let conversation_id = terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, ctx| {
                let conversation_id = controller.bind_native_prompt_conversation(None, ctx);
                controller.action_model.update(ctx, |_, ctx| {
                    ctx.emit(BlocklistAIActionEvent::FinishedAction {
                        action_id: rejected.clone(),
                        conversation_id,
                        cancellation_reason: Some(CancellationReason::ManuallyCancelled),
                    });
                    ctx.emit(BlocklistAIActionEvent::FinishedAction {
                        action_id: superseded.clone(),
                        conversation_id,
                        cancellation_reason: Some(CancellationReason::FollowUpSubmitted {
                            is_for_same_conversation: true,
                        }),
                    });
                });
                conversation_id
            })
        });

        terminal.update(&mut app, |terminal, ctx| {
            terminal.ai_controller().update(ctx, |controller, _| {
                assert!(
                    controller
                        .byop_declined_actions
                        .contains(conversation_id, &rejected)
                );
                assert!(
                    !controller
                        .byop_declined_actions
                        .contains(conversation_id, &superseded)
                );
            });
        });
    });
}
