// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn call(fn_arguments: Value) -> ToolCall {
    ToolCall {
        call_id: "call-1".to_owned(),
        fn_name: "create_file".to_owned(),
        fn_arguments,
        thought_signatures: None,
    }
}

#[test]
fn token_limit_and_dropped_stream_are_cut_offs() {
    let max_tokens = StopReason::from("length".to_owned());
    let anthropic_max_tokens = StopReason::from("max_tokens".to_owned());
    let completed = StopReason::from("stop".to_owned());
    let tool_use = StopReason::from("tool_calls".to_owned());

    assert_eq!(
        generation_cut_off(Some(&max_tokens), 1),
        Some(GenerationCutOff::TokenLimit)
    );
    assert_eq!(
        generation_cut_off(Some(&anthropic_max_tokens), 1),
        Some(GenerationCutOff::TokenLimit)
    );
    assert_eq!(generation_cut_off(Some(&completed), 1), None);
    assert_eq!(generation_cut_off(Some(&tool_use), 1), None);
    // A provider that reports no stop reason but closes its stream properly.
    assert_eq!(generation_cut_off(None, 1), None);
    // No closing event at all: the connection was dropped.
    assert_eq!(
        generation_cut_off(None, 0),
        Some(GenerationCutOff::StreamDropped)
    );
}

#[test]
fn only_unfinished_raw_arguments_are_incomplete() {
    assert!(tool_call_arguments_are_incomplete(&call(json!(
        "{\"path\":\"a.rs\",\"content\":\"fn main() {"
    ))));
    assert!(tool_call_arguments_are_incomplete(&call(json!(""))));
    // Complete arguments, parsed or still a string, are left to the tool to judge.
    assert!(!tool_call_arguments_are_incomplete(&call(
        json!({"path": "a.rs"})
    )));
    assert!(!tool_call_arguments_are_incomplete(&call(json!(
        "{\"path\":\"a.rs\"}"
    ))));
    assert!(!tool_call_arguments_are_incomplete(&call(json!({}))));
}

#[test]
fn result_tells_a_token_limit_from_a_dropped_stream() {
    let token_limit =
        truncated_output_result(GenerationCutOff::TokenLimit, "create_file", "{\"path\":");
    let dropped =
        truncated_output_result(GenerationCutOff::StreamDropped, "create_file", "{\"path\":");

    for result in [&token_limit, &dropped] {
        assert_eq!(result["error"], "truncated_output");
        assert_eq!(result["tool"], "create_file");
        assert_eq!(result["received_args_bytes"], 8);
        assert!(result["hint"].as_str().unwrap().contains("smaller payload"));
        // The controller's auto-resume check looks for this exact text.
        assert!(result.to_string().contains(r#""error":"truncated_output""#));
    }
    assert_eq!(token_limit["reason"], "token_limit");
    assert!(
        token_limit["detail"]
            .as_str()
            .unwrap()
            .contains("token limit")
    );
    assert_eq!(dropped["reason"], "stream_interrupted");
    assert!(
        dropped["detail"]
            .as_str()
            .unwrap()
            .contains("connection to the provider closed")
    );
}

#[test]
fn result_is_classified_like_an_invalid_arguments_result() {
    let content =
        truncated_output_result(GenerationCutOff::TokenLimit, "create_file", "{").to_string();
    let result = make_tool_call_result_message("task-1", "req-1", "call-1".to_owned(), content);
    assert!(matches!(
        persisted_tool_result_kind(&result, None),
        TerminalResultKind::StructuredError
    ));

    let unreadable = make_tool_call_result_message(
        "task-1",
        "req-1",
        "call-1".to_owned(),
        r#"{"error":"truncated_output","tool":"create_file""#.to_owned(),
    );
    assert!(matches!(
        persisted_tool_result_kind(&unreadable, None),
        TerminalResultKind::UnreadableLocalInterception
    ));
}
