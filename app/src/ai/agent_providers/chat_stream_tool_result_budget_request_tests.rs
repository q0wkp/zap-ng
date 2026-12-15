// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn shell_tool() -> api::message::tool_call::Tool {
    use api::message::tool_call::run_shell_command::WaitUntilCompleteValue;

    api::message::tool_call::Tool::RunShellCommand(api::message::tool_call::RunShellCommand {
        command: "docker logs --since 2h app".to_owned(),
        is_read_only: true,
        uses_pager: false,
        is_risky: false,
        citations: vec![],
        wait_until_complete_value: Some(WaitUntilCompleteValue::WaitUntilComplete(true)),
        risk_category: 0,
    })
}

fn params_with_results(outputs: &[String]) -> RequestParams {
    let mut messages = vec![make_user_query_message(
        "task-1",
        "req-1",
        "why did it crash?".to_owned(),
        &[],
    )];
    for (i, output) in outputs.iter().enumerate() {
        let call_id = format!("call-{i}");
        messages.push(make_tool_call_message(
            "task-1",
            "req-1",
            &call_id,
            shell_tool(),
        ));
        messages.push(make_tool_call_result_message(
            "task-1",
            "req-1",
            call_id,
            serde_json::json!({
                "status": "completed",
                "command_id": format!("block-{i}"),
                "exit_code": 1,
                "output": output,
            })
            .to_string(),
        ));
    }
    let task = api::Task {
        id: "task-1".to_owned(),
        messages,
        dependencies: None,
        description: String::new(),
        summary: String::new(),
        server_data: String::new(),
    };
    RequestParams::new_for_test(vec![], vec![task])
}

fn results(request: &ChatRequest) -> Vec<(String, String)> {
    request
        .messages
        .iter()
        .flat_map(|m| m.content.tool_responses())
        .map(|r| (r.call_id.clone(), r.content.clone()))
        .collect()
}

fn build(params: &RequestParams) -> ChatRequest {
    build_chat_request(
        params,
        false,
        AgentProviderApiType::OpenAi,
        attachment_caps::AttachmentCaps::default(),
        None,
    )
    .expect("request")
}

#[test]
fn an_oversized_tool_result_is_capped_the_same_in_every_request() {
    let huge = "container log line\n".repeat(200_000);
    let params = params_with_results(std::slice::from_ref(&huge));
    let first = results(&build(&params));
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].0, "call-0");
    assert_eq!(
        first[0].1,
        tool_result_budget::cap(params.tasks[0].messages[2].server_message_data.clone())
    );
    assert!(tool_result_budget::wire_len(&first[0].1) <= tool_result_budget::MAX_RESULT_BYTES);
    // Below a compaction trigger the result goes out the same way in the next request.
    assert_eq!(results(&build(&params)), first);
}

#[test]
fn a_triggered_compaction_trims_the_result_to_head_marker_and_tail() {
    let huge = "container log line\n".repeat(200_000);
    let mut params = params_with_results(std::slice::from_ref(&huge));
    let result_message_id = params.tasks[0].messages[2].id.clone();
    let mut state = byop_compaction::state::CompactionState::default();
    state.mark_tool_compacted(result_message_id, 1);
    params.compaction_state = Some(state);
    let request = build(&params);
    let results = results(&request);
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0].1,
        byop_compaction::algorithm::trim_text(&tool_result_budget::cap(
            params.tasks[0].messages[2].server_message_data.clone()
        ))
    );
    assert!(results[0].1.contains("middle pruned"));
    // The stored history is untouched.
    assert_eq!(
        params.tasks[0].messages[2].server_message_data,
        serde_json::json!({
            "status": "completed",
            "command_id": "block-0",
            "exit_code": 1,
            "output": huge,
        })
        .to_string()
    );
}
