// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::test_util::ai_agent_tasks::create_api_task;

fn reasoning_item() -> String {
    json!({
        "id": "rs_1",
        "type": "reasoning",
        "summary": [],
        "encrypted_content": "gAAAA-encrypted",
    })
    .to_string()
}

fn scope() -> ReasoningScope {
    ReasoningScope::new("https://api.openai.com/v1/", "gpt-5")
}

fn thought_signatures(msg: &ChatMessage) -> Vec<&str> {
    msg.content.thought_signatures()
}

fn tool_call() -> ToolCall {
    ToolCall {
        call_id: "c1".to_string(),
        fn_name: "echo".to_string(),
        fn_arguments: json!({}),
        thought_signatures: None,
    }
}

#[test]
fn reasoning_items_lead_the_first_assistant_message_of_their_turn() {
    let mut buf = AssistantBuffer::new(false);
    buf.text = Some("calling".to_string());
    buf.tool_calls = vec![tool_call()];
    buf.reasoning_items = vec![reasoning_item()];
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(msgs.len(), 2);
    assert!(matches!(
        msgs[0].content.parts().first(),
        Some(ContentPart::ThoughtSignature(_))
    ));
    assert_eq!(
        thought_signatures(&msgs[0]),
        vec![reasoning_item().as_str()]
    );
    assert!(thought_signatures(&msgs[1]).is_empty());

    let mut buf = AssistantBuffer::new(false);
    buf.tool_calls = vec![tool_call()];
    buf.reasoning_items = vec![reasoning_item()];
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(
        thought_signatures(&msgs[0]),
        vec![reasoning_item().as_str()]
    );
    assert!(buf.reasoning_items.is_empty());
}

fn params_with_kept_reasoning() -> RequestParams {
    let mut carrier = make_reasoning_message("task-1", "req-0", String::new());
    carrier.server_message_data =
        responses_reasoning::encode(&scope(), &[reasoning_item()]).expect("kept");
    let history = vec![
        make_user_query_message("task-1", "req-0", "first".to_owned(), &[]),
        make_agent_output_message("task-1", "req-0", "answer".to_owned()),
        carrier,
    ];
    let input = AIAgentInput::UserQuery {
        query: "next".to_owned(),
        context: Arc::from([]),
        static_query_type: None,
        referenced_attachments: HashMap::new(),
        user_query_mode: UserQueryMode::default(),
        running_command: None,
        intended_agent: None,
    };
    RequestParams::new_for_test(vec![input], vec![create_api_task("task-1", history)])
}

fn assistant_signatures(scope: Option<&ReasoningScope>) -> Vec<String> {
    let req = build_chat_request(
        &params_with_kept_reasoning(),
        false,
        AgentProviderApiType::OpenAiResp,
        attachment_caps::AttachmentCaps::default(),
        scope,
    )
    .expect("request builds");
    req.messages
        .iter()
        .filter(|msg| msg.role == ChatRole::Assistant)
        .flat_map(|msg| msg.content.thought_signatures())
        .map(str::to_owned)
        .collect()
}

#[test]
fn kept_reasoning_items_go_back_with_their_turn() {
    assert_eq!(assistant_signatures(Some(&scope())), vec![reasoning_item()]);
}

#[test]
fn kept_reasoning_items_stay_out_of_other_requests() {
    assert!(assistant_signatures(None).is_empty());
    let other_model = ReasoningScope::new("https://api.openai.com/v1/", "gpt-5-mini");
    assert!(assistant_signatures(Some(&other_model)).is_empty());
}
