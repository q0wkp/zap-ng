// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn action(id: &str) -> AIAgentActionId {
    AIAgentActionId::from(id.to_owned())
}

#[test]
fn the_declined_result_is_compact_json_that_names_the_user() {
    let value: serde_json::Value = serde_json::from_str(DECLINED_BY_USER_RESULT).unwrap();
    assert_eq!(value, serde_json::json!({ "status": "declined_by_user" }));
    assert_eq!(DECLINED_BY_USER_RESULT, value.to_string());
}

#[test]
fn only_an_action_the_user_cancelled_is_recorded() {
    let conversation = AIConversationId::new();
    let mut declined = DeclinedActions::default();

    declined.observe_finished_action(
        conversation,
        &action("rejected"),
        Some(CancellationReason::ManuallyCancelled),
    );
    declined.observe_finished_action(conversation, &action("finished"), None);
    for (id, reason) in [
        (
            "follow-up",
            CancellationReason::FollowUpSubmitted {
                is_for_same_conversation: true,
            },
        ),
        ("user-command", CancellationReason::UserCommandExecuted),
        ("reverted", CancellationReason::Reverted),
        ("deleted", CancellationReason::Deleted),
        (
            "command-finished",
            CancellationReason::CommandFinishedDuringInlineAgentView,
        ),
        ("takeover", CancellationReason::CLISubagentUserTakeover),
        ("shell-exit", CancellationReason::AgentExitedShell),
        ("hook", CancellationReason::HookEndedRun),
    ] {
        declined.observe_finished_action(conversation, &action(id), Some(reason));
        assert!(!declined.contains(conversation, &action(id)), "{id}");
    }

    assert!(declined.contains(conversation, &action("rejected")));
    assert!(!declined.contains(conversation, &action("finished")));
}

#[test]
fn a_record_belongs_to_its_conversation_and_goes_with_it() {
    let first = AIConversationId::new();
    let second = AIConversationId::new();
    let mut declined = DeclinedActions::default();
    declined.observe_finished_action(
        first,
        &action("call_0"),
        Some(CancellationReason::ManuallyCancelled),
    );
    declined.observe_finished_action(
        second,
        &action("call_1"),
        Some(CancellationReason::ManuallyCancelled),
    );

    assert!(
        !declined.contains(second, &action("call_0")),
        "the same tool call id in another conversation was not declined"
    );

    declined.forget_conversation(first);
    assert!(!declined.contains(first, &action("call_0")));
    assert!(declined.contains(second, &action("call_1")));
}
