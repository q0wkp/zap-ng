// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use genai::chat::StopReason;

use super::*;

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

fn summary_params() -> RequestParams {
    let task = api::Task {
        id: "task-1".to_owned(),
        messages: vec![
            make_user_query_message("task-1", "req-1", "list the files".to_owned(), &[]),
            make_tool_call_message("task-1", "req-1", "call-1", shell_tool()),
            make_tool_call_result_message(
                "task-1",
                "req-1",
                "call-1".to_owned(),
                r#"{"status":"completed","output":"a.txt"}"#.to_owned(),
            ),
            make_agent_output_message("task-1", "req-1", "There is a.txt.".to_owned()),
        ],
        dependencies: None,
        description: String::new(),
        summary: String::new(),
        server_data: String::new(),
    };
    let mut params = RequestParams::new_for_test(
        vec![AIAgentInput::SummarizeConversation {
            prompt: None,
            context: Arc::from(Vec::new()),
            overflow: true,
        }],
        vec![task],
    );
    params.compaction_config = Some(byop_compaction::CompactionConfig {
        retain_ratio: 0.0,
        ..Default::default()
    });
    params
}

#[test]
fn a_summary_request_replays_the_conversations_tools_and_tool_history() {
    for api_type in [
        AgentProviderApiType::OpenAi,
        AgentProviderApiType::Anthropic,
    ] {
        let request = build_chat_request(
            &summary_params(),
            false,
            api_type,
            attachment_caps::AttachmentCaps::default(),
            None,
        )
        .expect("summary request");
        assert!(
            request.tools.is_some(),
            "{api_type:?}: the conversation's tools were dropped"
        );
        assert!(
            request.messages.iter().any(|m| {
                !m.content.tool_calls().is_empty() || !m.content.tool_responses().is_empty()
            }),
            "{api_type:?}: the summarized history lost its tool parts"
        );
        let text: String = request
            .messages
            .iter()
            .flat_map(|m| m.content.texts())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("list the files"), "{text}");
        assert!(
            text.ends_with(byop_compaction::prompt::COMPACTION_INSTRUCTION),
            "the instruction is not the final user message"
        );
    }
}

#[test]
fn a_normal_request_still_offers_tools() {
    let mut params = summary_params();
    params.input = vec![];
    let request = build_chat_request(
        &params,
        false,
        AgentProviderApiType::OpenAi,
        attachment_caps::AttachmentCaps::default(),
        None,
    )
    .expect("request");
    assert!(request.tools.is_some());
}

#[test]
fn the_summary_source_names_what_the_request_summarized() {
    let params = summary_params();
    let source = summary_source(&params);
    let ids: Vec<String> = params.tasks[0]
        .messages
        .iter()
        .map(|m| m.id.clone())
        .collect();
    assert_eq!(source.head_message_ids, ids);
    assert_eq!(source.history_message_ids.len(), 4);
    assert_eq!(source.completed_compactions, 0);
    assert!(has_summarizable_history(&params));
}

#[test]
fn a_summary_is_short_for_a_small_window() {
    use byop_compaction::overflow::ModelLimit;
    assert_eq!(summary_max_output_tokens(ModelLimit::FALLBACK), 8_000);
    let small = ModelLimit::for_model(16_000, 4_096, None).unwrap();
    assert_eq!(summary_max_output_tokens(small), 4_000);
    let tight_output = ModelLimit::for_model(200_000, 2_048, None).unwrap();
    assert_eq!(summary_max_output_tokens(tight_output), 2_048);
}

#[test]
fn only_a_finished_text_summary_is_used() {
    let completed = StopReason::Completed("stop".to_owned());
    assert_eq!(summary_problem("summary", 0, Some(&completed)), None);
    assert_eq!(summary_problem("summary", 0, None), None);
    assert!(
        summary_problem("summ", 0, Some(&StopReason::MaxTokens("length".to_owned()))).is_some()
    );
    assert!(summary_problem("summary", 1, Some(&completed)).is_some());
    assert!(summary_problem("", 0, Some(&StopReason::ToolCall("tool_use".to_owned()))).is_some());
    assert!(summary_problem(" \n", 0, Some(&completed)).is_some());
}

#[test]
fn the_finished_event_reports_the_usage() {
    let usage = finished_token_usage("model-a", 1_200, 300, 1_000, 50);
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].model_id, "model-a");
    assert_eq!(usage[0].total_input, 1_200);
    assert_eq!(usage[0].output, 300);
    assert_eq!(usage[0].input_cache_read, 1_000);
    assert_eq!(usage[0].input_cache_write, 50);
    assert!(finished_token_usage("model-a", 0, 0, 0, 0).is_empty());

    let event = make_finished_done(None, usage);
    let Some(api::response_event::Type::Finished(finished)) = event.r#type else {
        panic!("not a finished event");
    };
    assert_eq!(finished.token_usage.len(), 1);
}

#[test]
fn a_request_is_estimated_at_two_bytes_a_token() {
    let req = ChatRequest::from_messages(vec![
        ChatMessage::user("x".repeat(1_000)),
        ChatMessage::from(ToolResponse::new("call-1".to_owned(), "y".repeat(3_000))),
    ])
    .with_system("z".repeat(1_000));
    assert_eq!(estimate_chat_request_tokens(&req), 2_500);
}
