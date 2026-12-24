use std::path::PathBuf;

use cloud_object_models::AgentModeCommandExecutionPredicate;
use serde_json::json;
use warp_core::execution_mode::{AppExecutionMode, ExecutionMode};
use warp_util::path::EscapeChar;
use warpui::{App, SingletonEntity};

use super::super::protocol::ToolCallFields;
use super::{PolicyDecision, PolicyRequest};
use crate::ai::blocklist::{BlocklistAIPermissions, command_blacklist};
use crate::test_util::terminal::{add_window_with_terminal, initialize_app_for_terminal_view};

fn tool_call(value: serde_json::Value) -> ToolCallFields {
    serde_json::from_value(value).expect("fixture should deserialize")
}

#[test]
fn permission_requests_are_reduced_to_what_policy_cares_about() {
    assert_eq!(
        PolicyRequest::for_tool_call(&tool_call(json!({
            "toolCallId": "c1",
            "kind": "execute",
            "rawInput": { "command": "rm -rf build" }
        }))),
        Some(PolicyRequest::Execute {
            command: "rm -rf build".to_owned()
        })
    );
    assert_eq!(
        PolicyRequest::for_tool_call(&tool_call(json!({
            "toolCallId": "c2",
            "kind": "edit",
            "locations": [{ "path": "src/a.rs", "line": 3 }],
            "content": [{ "type": "diff", "path": "src/b.rs", "newText": "x" }],
            "rawInput": { "file_path": "src/c.rs" }
        }))),
        Some(PolicyRequest::WriteFiles {
            paths: vec![
                PathBuf::from("src/a.rs"),
                PathBuf::from("src/b.rs"),
                PathBuf::from("src/c.rs"),
            ]
        })
    );
    assert_eq!(
        PolicyRequest::for_tool_call(&tool_call(json!({
            "toolCallId": "c3",
            "kind": "read",
            "rawInput": { "path": "README.md" }
        }))),
        None,
        "reads have no hard refusal in Warp's policy"
    );
    assert_eq!(
        PolicyRequest::for_tool_call(&tool_call(json!({ "toolCallId": "c4" }))),
        None,
        "a bare tool call id carries nothing to evaluate"
    );
    assert_eq!(
        PolicyRequest::for_tool_call(&tool_call(json!({
            "toolCallId": "c5",
            "rawInput": { "command": "rm -rf build" }
        }))),
        Some(PolicyRequest::Execute {
            command: "rm -rf build".to_owned()
        }),
        "a command is evaluated although its kind is not repeated"
    );
}

/// The decision on `request` with `rm` on the ask list, and `wipe` and `scrub` on the deny list,
/// the latter allowed in a sandbox.
fn decision(mode: ExecutionMode, is_sandboxed: bool, request: PolicyRequest) -> PolicyDecision {
    let (tx, rx) = std::sync::mpsc::channel();
    App::test((), move |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        AppExecutionMode::handle(&app).update(&mut app, |current, ctx| {
            *current = AppExecutionMode::new(mode, is_sandboxed, ctx);
        });
        let terminal = add_window_with_terminal(&mut app, None);
        let entry = |pattern| AgentModeCommandExecutionPredicate::new_regex(pattern).unwrap();
        BlocklistAIPermissions::handle(&app).update(&mut app, |permissions, ctx| {
            permissions
                .add_command_to_autoexecution_denylist(entry("rm .*"), ctx)
                .unwrap();
        });
        app.update(|ctx| {
            command_blacklist::add("wipe .*", ctx);
            command_blacklist::add("scrub .*", ctx);
            command_blacklist::toggle_allowed_in_sandbox(&entry("scrub .*"), ctx);
        });
        terminal.update(&mut app, |terminal, ctx| {
            let terminal_view_id = ctx.view_id();
            terminal.ai_controller().update(ctx, |controller, ctx| {
                controller.bind_native_prompt_conversation(None, ctx);
                tx.send(request.evaluate(controller, terminal_view_id, EscapeChar::Backslash, ctx))
                    .unwrap();
            });
        });
    });
    rx.recv().unwrap()
}

fn run(command: &str) -> PolicyRequest {
    PolicyRequest::Execute {
        command: command.to_owned(),
    }
}

#[test]
fn in_a_window_the_deny_list_refuses_and_the_ask_list_asks() {
    let decide = |request| decision(ExecutionMode::App, false, request);
    assert!(matches!(
        decide(run("wipe disk")),
        PolicyDecision::Deny { .. }
    ));
    assert_eq!(
        decide(run("rm -rf build")),
        PolicyDecision::Ask {
            command: "rm -rf build".to_owned()
        }
    );
    assert!(
        matches!(
            decide(run("rm a && wipe disk")),
            PolicyDecision::Deny { .. }
        ),
        "the deny list comes first"
    );
    assert_eq!(
        decide(run("cargo test")),
        PolicyDecision::Allow,
        "what is on neither list is left to the agent's own settings"
    );
    assert!(matches!(
        decide(PolicyRequest::write("/repo/.warp/.mcp.json")),
        PolicyDecision::Deny { .. }
    ));
    assert_eq!(
        decide(PolicyRequest::write("/repo/src/main.rs")),
        PolicyDecision::Allow
    );
}

#[test]
fn an_unattended_run_refuses_what_it_would_have_to_ask_about() {
    let decide = |request| decision(ExecutionMode::Sdk, false, request);
    assert!(matches!(
        decide(run("rm -rf build")),
        PolicyDecision::Deny { .. }
    ));
    assert!(matches!(
        decide(run("scrub disk")),
        PolicyDecision::Deny { .. }
    ));
    assert_eq!(decide(run("cargo test")), PolicyDecision::Allow);
}

#[test]
fn a_deny_list_entry_allowed_in_a_sandbox_runs_there() {
    let decide = |request| decision(ExecutionMode::Sdk, true, request);
    assert_eq!(decide(run("scrub disk")), PolicyDecision::Allow);
    assert!(matches!(
        decide(run("wipe disk")),
        PolicyDecision::Deny { .. }
    ));
}
