// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use serial_test::serial;

use super::*;
use crate::ai::agent_providers::secret_redaction::tests::{SECRET, SecretPattern};
use crate::test_util::ai_agent_tasks::create_api_task;

/// The secret in the user rules (system prompt), an earlier user query and answer, the
/// current query and its selected-text context.
fn params_with_secret_everywhere(input: AIAgentInput) -> RequestParams {
    let history = vec![
        make_user_query_message("task-1", "req-0", format!("earlier I pasted {SECRET}"), &[]),
        make_agent_output_message("task-1", "req-0", format!("noted {SECRET}")),
    ];
    let mut params =
        RequestParams::new_for_test(vec![input], vec![create_api_task("task-1", history)]);
    params.user_rules = vec![(None, format!("the deploy key is {SECRET}"))];
    let mut state = byop_compaction::state::CompactionState::default();
    state.record_runtime_context(
        None,
        format!("<system-reminder>the deploy key is {SECRET}</system-reminder>"),
    );
    params.compaction_state = Some(state);
    params
}

fn user_query() -> AIAgentInput {
    AIAgentInput::UserQuery {
        query: format!("now use {SECRET}"),
        context: Arc::from([AIAgentContext::SelectedText(format!("selected {SECRET}"))]),
        static_query_type: None,
        referenced_attachments: HashMap::new(),
        user_query_mode: UserQueryMode::default(),
        running_command: None,
        intended_agent: None,
    }
}

fn outbound_wire(params: &RequestParams, api_type: AgentProviderApiType) -> String {
    let req = build_outbound_chat_request(
        params,
        false,
        api_type,
        attachment_caps::AttachmentCaps::default(),
        None,
    )
    .expect("request builds");
    serde_json::to_string(&req).expect("request serializes")
}

#[test]
#[serial]
fn a_user_query_request_carries_no_secret_when_redaction_is_on() {
    let _pattern = SecretPattern::set();
    let mut params = params_with_secret_everywhere(user_query());
    for api_type in [
        AgentProviderApiType::OpenAi,
        AgentProviderApiType::Anthropic,
    ] {
        params.should_redact_secrets = false;
        let unredacted = outbound_wire(&params, api_type);
        assert!(
            unredacted.matches(SECRET).count() >= 5,
            "the fixture puts the secret in five places: {unredacted}"
        );

        params.should_redact_secrets = true;
        let redacted = outbound_wire(&params, api_type);
        assert!(!redacted.contains(SECRET), "a secret is sent: {redacted}");
    }
}

#[test]
#[serial]
fn a_summarization_request_carries_no_secret_when_redaction_is_on() {
    let _pattern = SecretPattern::set();
    let mut params = params_with_secret_everywhere(AIAgentInput::SummarizeConversation {
        prompt: Some(format!("keep {SECRET} in the summary")),
        context: Arc::from([AIAgentContext::SelectedText(format!("selected {SECRET}"))]),
        overflow: false,
    });
    let unredacted = outbound_wire(&params, AgentProviderApiType::OpenAi);
    assert!(unredacted.contains(SECRET), "{unredacted}");

    params.should_redact_secrets = true;
    let redacted = outbound_wire(&params, AgentProviderApiType::OpenAi);
    assert!(!redacted.contains(SECRET), "a secret is sent: {redacted}");
}
