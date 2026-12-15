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

const GEMINI_SIGNATURE: &str = "Z2VtaW5pLXNpZw==";

fn gemini_scope() -> ReasoningScope {
    ReasoningScope::for_adapter(
        AdapterKind::Gemini,
        "https://generativelanguage.googleapis.com/v1beta/",
        "gemini-3-pro",
    )
    .expect("Gemini's signatures are kept")
}

#[test]
fn gemini_signatures_go_with_the_first_tool_call_of_their_turn() {
    let mut buf = AssistantBuffer::new(false);
    buf.text = Some("calling".to_string());
    buf.tool_calls = vec![tool_call()];
    buf.reasoning_items = vec![GEMINI_SIGNATURE.to_string()];
    buf.reasoning_items_with_tool_calls = true;
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(msgs.len(), 2);
    assert!(thought_signatures(&msgs[0]).is_empty());
    assert!(matches!(
        msgs[1].content.parts().first(),
        Some(ContentPart::ThoughtSignature(_))
    ));
    assert_eq!(thought_signatures(&msgs[1]), vec![GEMINI_SIGNATURE]);

    // A turn without a tool call keeps them with its text.
    let mut buf = AssistantBuffer::new(false);
    buf.text = Some("done".to_string());
    buf.reasoning_items = vec![GEMINI_SIGNATURE.to_string()];
    buf.reasoning_items_with_tool_calls = true;
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(thought_signatures(&msgs[0]), vec![GEMINI_SIGNATURE]);
}

fn shell_tool() -> api::message::tool_call::Tool {
    use api::message::tool_call::run_shell_command::WaitUntilCompleteValue;

    api::message::tool_call::Tool::RunShellCommand(api::message::tool_call::RunShellCommand {
        command: "ls".to_owned(),
        is_read_only: true,
        uses_pager: false,
        is_risky: false,
        citations: vec![],
        wait_until_complete_value: Some(WaitUntilCompleteValue::WaitUntilComplete(true)),
        risk_category: 0,
    })
}

/// A Gemini turn as the stream stores it: its text, the carrier of its signature, its tool
/// call and the call's result.
fn params_with_a_gemini_tool_turn() -> RequestParams {
    let mut carrier = make_reasoning_message("task-1", "req-0", String::new());
    carrier.server_message_data =
        responses_reasoning::encode(&gemini_scope(), &[GEMINI_SIGNATURE.to_owned()]).expect("kept");
    let history = vec![
        make_user_query_message("task-1", "req-0", "list the files".to_owned(), &[]),
        make_agent_output_message("task-1", "req-0", "Listing them.".to_owned()),
        carrier,
        make_tool_call_message("task-1", "req-0", "call-1", shell_tool()),
        make_tool_call_result_message(
            "task-1",
            "req-0",
            "call-1".to_owned(),
            json!({"status": "completed", "command_id": "block-1", "exit_code": 0, "output": "a.rs"})
                .to_string(),
        ),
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

#[test]
fn a_kept_gemini_signature_goes_back_with_its_tool_call() {
    let req = build_chat_request(
        &params_with_a_gemini_tool_turn(),
        false,
        AgentProviderApiType::Gemini,
        attachment_caps::AttachmentCaps::default(),
        Some(&gemini_scope()),
    )
    .expect("request builds");
    let with_signature: Vec<&ChatMessage> = req
        .messages
        .iter()
        .filter(|msg| !msg.content.thought_signatures().is_empty())
        .collect();
    assert_eq!(with_signature.len(), 1);
    assert_eq!(
        with_signature[0].content.thought_signatures(),
        vec![GEMINI_SIGNATURE]
    );
    assert!(
        !with_signature[0].content.tool_calls().is_empty(),
        "the signature rides with the tool call, as Gemini gave it"
    );
}
