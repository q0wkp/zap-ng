use std::path::PathBuf;

use cloud_object_models::AgentModeCommandExecutionPredicate;
use serde_json::json;
use warp_core::execution_mode::{AppExecutionMode, ExecutionMode};
use warp_util::path::EscapeChar;
use warpui::{App, SingletonEntity};

use super::super::protocol::{PermissionOption, PermissionOutcome, ToolCallFields};
use super::{effect_of, options_of, outcome_of, refuses_write, verdict};
use crate::ai::blocklist::{
    BlocklistAIPermissions, ExternalAnswer, ExternalEffect, ExternalOptionKind,
    ExternalPermissionOption, ExternalPermissionVerdict, command_blacklist,
};
use crate::test_util::terminal::{add_window_with_terminal, initialize_app_for_terminal_view};

fn tool_call(value: serde_json::Value) -> ToolCallFields {
    serde_json::from_value(value).expect("fixture should deserialize")
}

#[test]
fn permission_requests_are_reduced_to_what_zapng_has_rules_about() {
    assert_eq!(
        effect_of(&tool_call(json!({
            "toolCallId": "c1",
            "kind": "execute",
            "rawInput": { "command": "rm -rf build" }
        }))),
        ExternalEffect::RunCommand("rm -rf build".to_owned())
    );
    assert_eq!(
        effect_of(&tool_call(json!({
            "toolCallId": "c2",
            "kind": "edit",
            "locations": [{ "path": "src/a.rs", "line": 3 }],
            "content": [{ "type": "diff", "path": "src/b.rs", "newText": "x" }],
            "rawInput": { "file_path": "src/c.rs" }
        }))),
        ExternalEffect::WriteFiles(vec![
            PathBuf::from("src/a.rs"),
            PathBuf::from("src/b.rs"),
            PathBuf::from("src/c.rs"),
        ])
    );
    assert_eq!(
        effect_of(&tool_call(json!({
            "toolCallId": "c3",
            "kind": "read",
            "rawInput": { "path": "README.md" }
        }))),
        ExternalEffect::Other,
        "no rule is about reads"
    );
    assert_eq!(
        effect_of(&tool_call(json!({ "toolCallId": "c4" }))),
        ExternalEffect::Other,
        "a bare tool call id carries nothing to evaluate"
    );
    assert_eq!(
        effect_of(&tool_call(json!({
            "toolCallId": "c5",
            "rawInput": { "command": "rm -rf build" }
        }))),
        ExternalEffect::RunCommand("rm -rf build".to_owned()),
        "a command is evaluated although its kind is not repeated"
    );
}

fn option(id: &str, name: &str, kind: &str) -> PermissionOption {
    serde_json::from_value(json!({ "optionId": id, "name": name, "kind": kind })).unwrap()
}

fn options() -> Vec<ExternalPermissionOption> {
    options_of(vec![
        option("always", "Yes, and don't ask again", "allow_always"),
        option("once", "Yes", "allow_once"),
        option("no", "No, and tell Claude what to do", "reject_once"),
    ])
}

/// The verdict on `effect` in a pane whose conversation the harness has bound, with `rm` on the
/// ask list, and `wipe` and `scrub` on the deny list, the latter allowed in a sandbox.
fn decide(
    mode: ExecutionMode,
    is_sandboxed: bool,
    effect: ExternalEffect,
    options: Vec<ExternalPermissionOption>,
) -> ExternalPermissionVerdict {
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
                let write = |path: &str| {
                    refuses_write(controller, PathBuf::from(path), terminal_view_id, ctx)
                };
                assert_eq!(write("/repo/.warp/.mcp.json"), !is_sandboxed);
                assert!(!write("/repo/src/main.rs"));
                tx.send(verdict(
                    controller,
                    &effect,
                    &options,
                    terminal_view_id,
                    EscapeChar::Backslash,
                    ctx,
                ))
                .unwrap();
            });
        });
    });
    rx.recv().unwrap()
}

fn run(command: &str) -> ExternalEffect {
    ExternalEffect::RunCommand(command.to_owned())
}

fn is_refused(verdict: ExternalPermissionVerdict) -> bool {
    matches!(verdict, ExternalPermissionVerdict::Refuse { .. })
}

fn approves(id: &str, verdict: ExternalPermissionVerdict) -> bool {
    matches!(verdict, ExternalPermissionVerdict::Approve(option) if option.id == id)
}

#[test]
fn in_a_window_the_user_is_asked_whatever_the_lists_say() {
    for command in ["cargo test", "rm -rf build", "wipe disk"] {
        assert_eq!(
            decide(ExecutionMode::App, false, run(command), options()),
            ExternalPermissionVerdict::Ask,
            "{command}"
        );
    }
}

#[test]
fn an_unattended_run_allows_once_and_refuses_what_it_would_have_to_ask_about() {
    let decide = |effect| decide(ExecutionMode::Sdk, false, effect, options());
    assert!(is_refused(decide(run("rm -rf build"))));
    assert!(is_refused(decide(run("scrub disk"))));
    assert!(is_refused(decide(ExternalEffect::WriteFiles(vec![
        PathBuf::from("/repo/.warp/.mcp.json")
    ]))));
    assert!(approves("once", decide(run("cargo test"))));
    assert!(approves("once", decide(ExternalEffect::Other)));
}

#[test]
fn an_unattended_run_goes_on_with_what_it_is_offered() {
    let decide = |options| {
        decide(
            ExecutionMode::Sdk,
            false,
            ExternalEffect::Other,
            options_of(options),
        )
    };
    let odd = option("odd", "Odd", "some_future_kind");
    assert!(approves(
        "always",
        decide(vec![odd.clone(), option("always", "Yes", "allow_always")])
    ));
    assert!(approves("odd", decide(vec![odd])));
}

#[test]
fn a_deny_list_entry_allowed_in_a_sandbox_runs_there() {
    let decide = |effect| decide(ExecutionMode::Sdk, true, effect, options());
    assert!(approves("once", decide(run("scrub disk"))));
    assert!(is_refused(decide(run("wipe disk"))));
}

#[test]
fn options_keep_the_words_and_the_order_of_the_agent() {
    let shown = options_of(vec![
        option("b", "Second letter first", "reject_always"),
        option("a", " ", "allow_once"),
        option("c", "New", "some_future_kind"),
    ]);
    let shown: Vec<_> = shown
        .iter()
        .map(|option| (option.id.as_str(), option.name.as_str(), option.kind))
        .collect();
    assert_eq!(
        shown,
        [
            ("b", "Second letter first", ExternalOptionKind::RejectAlways),
            ("a", "a", ExternalOptionKind::AllowOnce),
            ("c", "New", ExternalOptionKind::Unknown),
        ]
    );
}

#[test]
fn the_agent_is_told_the_choice_and_a_refusal_never_allows() {
    let outcome = |answer, options: &[ExternalPermissionOption]| match outcome_of(answer, options) {
        PermissionOutcome::Selected { option_id } => Some(option_id),
        PermissionOutcome::Cancelled => None,
    };
    let options = options();
    assert_eq!(
        outcome(Some(ExternalAnswer::Chosen(options[0].clone())), &options).as_deref(),
        Some("always")
    );
    assert_eq!(
        outcome(Some(ExternalAnswer::Refused), &options).as_deref(),
        Some("no")
    );
    assert_eq!(outcome(Some(ExternalAnswer::Refused), &options[..2]), None);
    assert_eq!(outcome(None, &options), None);
}
