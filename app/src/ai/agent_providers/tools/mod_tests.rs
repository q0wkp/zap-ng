// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use serde_json::json;

use super::*;

#[test]
fn parses_the_invalid_arguments_payload() {
    let payload = json!({
        "error": "invalid_arguments",
        "detail": "missing field `operations`",
        "tool": "apply_file_diffs",
        "received_args": "{}",
        "hint": "Re-emit the tool call.",
    })
    .to_string();
    assert_eq!(
        parse_invalid_tool_call(&payload),
        Some(InvalidToolCall {
            tool_name: Some("apply_file_diffs".to_owned()),
            detail: Some("missing field `operations`".to_owned()),
        })
    );
}

#[test]
fn parses_the_todowrite_payload() {
    let payload = todowrite::invalid_arguments_result_to_json("bad todos".to_owned(), "{}");
    assert_eq!(
        parse_invalid_tool_call(&payload.to_string()),
        Some(InvalidToolCall {
            tool_name: Some(todowrite::TOOL_NAME.to_owned()),
            detail: Some("bad todos".to_owned()),
        })
    );
}

#[test]
fn parses_the_truncated_output_payload() {
    let payload = json!({
        "error": "truncated_output",
        "reason": "token_limit",
        "detail": "The response reached the output token limit.",
        "tool": "create_file",
        "received_args_bytes": 4096,
        "hint": "Make the call again with a smaller payload.",
    })
    .to_string();
    assert_eq!(
        parse_invalid_tool_call(&payload),
        Some(InvalidToolCall {
            tool_name: Some("create_file".to_owned()),
            detail: Some("The response reached the output token limit.".to_owned()),
        })
    );
}

#[test]
fn missing_or_empty_fields_are_none() {
    assert_eq!(
        parse_invalid_tool_call(r#"{"error":"invalid_arguments","tool":" ","detail":""}"#),
        Some(InvalidToolCall {
            tool_name: None,
            detail: None,
        })
    );
}

#[test]
fn other_payloads_are_not_invalid_tool_calls() {
    for payload in [
        "",
        "not json",
        r#"{"status":"cancelled"}"#,
        r#"{"_byop_intercepted":true,"status":"ok","message":"no todos"}"#,
        r#"{"error":"something_else","tool":"grep"}"#,
    ] {
        assert_eq!(parse_invalid_tool_call(payload), None, "{payload}");
    }
}

fn file_edits_result(notes: Vec<String>) -> AIAgentActionResult {
    use ai::agent::action_result::{AIAgentActionResultType, RequestFileEditsResult};
    use ai_types::TaskId;

    AIAgentActionResult {
        id: "tool_call".to_string().into(),
        task_id: TaskId::new("task".to_string()),
        result: AIAgentActionResultType::RequestFileEdits(RequestFileEditsResult::Success {
            diff: String::new(),
            updated_files: Vec::new(),
            deleted_files: vec!["gone.rs".to_string()],
            lines_added: 0,
            lines_removed: 0,
            notes,
        }),
    }
}

#[test]
fn edit_result_carries_match_notes() {
    let note = "a.rs: search block 1 matched line 2 only when leading whitespace is ignored";
    let json: serde_json::Value = serde_json::from_str(
        &serialize_action_result(&file_edits_result(vec![note.to_string()]))
            .expect("the edit result is serialized"),
    )
    .unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["notes"], json!([note]));
}

#[test]
fn edit_result_without_notes_has_no_notes_field() {
    let json: serde_json::Value = serde_json::from_str(
        &serialize_action_result(&file_edits_result(Vec::new()))
            .expect("the edit result is serialized"),
    )
    .unwrap();
    assert_eq!(json["status"], "ok");
    assert!(json.get("notes").is_none());
}

#[test]
fn a_busy_terminal_is_reported_to_the_model_as_busy() {
    use ai::agent::action_result::{AIAgentActionResultType, RequestCommandOutputResult};
    use ai_types::TaskId;

    let result = AIAgentActionResult {
        id: "tool_call".to_string().into(),
        task_id: TaskId::new("task".to_string()),
        result: AIAgentActionResultType::RequestCommandOutput(
            RequestCommandOutputResult::TerminalBusy {
                block_id: "running-block".to_string().into(),
                command: "ls".to_owned(),
            },
        ),
    };
    let json: serde_json::Value =
        serde_json::from_str(&serialize_action_result(&result).expect("serializes")).unwrap();
    assert_eq!(json["status"], "terminal_busy");
    assert_eq!(json["command"], "ls");
    assert_eq!(json["running_command_id"], "running-block");
}

fn description(tool: &str) -> &'static str {
    lookup(tool).expect("a registered tool").description
}

/// The model learns only from these static texts that a command it waits on can come back still
/// running, so they have to say when, and what to do then.
#[test]
fn run_shell_command_says_when_a_waited_command_comes_back_running() {
    let description = description("run_shell_command");

    assert_eq!(
        crate::ai::blocklist::ShellCommandExecutor::MAX_AGENT_DELAY_DURATION,
        std::time::Duration::from_secs(120)
    );
    assert!(description.contains("it has run for two minutes"));
    assert!(description.contains("done no work for about a minute"));
    assert!(description.contains("it has opened a full-screen program"));
    assert!(description.contains("Do NOT run it again"));
    assert!(description.contains("poll it with `read_shell_command_output`"));
    assert!(description.contains("quit it with `write_to_long_running_shell_command`"));
}

#[test]
fn run_shell_command_tells_the_model_not_to_start_interactive_programs() {
    let description = description("run_shell_command");

    assert!(description.contains("# Interactive programs"));
    assert!(description.contains("Do NOT start a REPL"));
    assert!(!description.contains("interactive REPLs"));
    assert!(!description.contains("hang forever"));
}

#[test]
fn the_follow_up_tools_take_any_running_command() {
    for tool in [
        "read_shell_command_output",
        "write_to_long_running_shell_command",
    ] {
        let first_line = description(tool).lines().next().expect("a description");
        assert!(
            first_line.contains("any command for which `run_shell_command` returned"),
            "{tool}: {first_line}"
        );
    }
    assert!(
        description("read_shell_command_output").contains("Never start the command a second time")
    );
}

fn run_shell_command_finished(output: &str) -> api::message::tool_call_result::Result {
    api::message::tool_call_result::Result::RunShellCommand(api::RunShellCommandResult {
        command: "ssh host".to_owned(),
        result: Some(api::run_shell_command_result::Result::CommandFinished(
            api::ShellCommandFinished {
                output: output.to_owned(),
                ..Default::default()
            },
        )),
        ..Default::default()
    })
}

#[test]
fn finished_ssh_command_with_a_live_session_is_not_reported_as_completed() {
    let established = format!("Last login: today{SSH_SESSION_ESTABLISHED_NOTE}");
    let value =
        (shell::RUN_SHELL_COMMAND.result_to_json)(&run_shell_command_finished(&established))
            .expect("a run_shell_command result");
    assert_eq!(value["status"], "ssh_session_established");
    assert_eq!(value["output"], established);

    let value = (shell::RUN_SHELL_COMMAND.result_to_json)(&run_shell_command_finished(
        "Connection to host closed.",
    ))
    .expect("a run_shell_command result");
    assert_eq!(value["status"], "completed");
}
