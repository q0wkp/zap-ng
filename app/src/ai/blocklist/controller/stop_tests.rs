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
