// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use serde_json::{Value, json};

use super::super::protocol::ToolCallFields;
use super::{Description, describe, note_of};
use crate::ai::blocklist::{ExternalFileChange, ExternalSubject};

fn described(call: Value) -> Description {
    let call: ToolCallFields = serde_json::from_value(call).unwrap();
    describe(&call, note_of(&call), None)
}

fn text(text: &str) -> Value {
    json!({ "type": "content", "content": { "type": "text", "text": text } })
}

#[test]
fn a_command_shows_with_what_the_agent_says_about_it() {
    assert_eq!(
        described(json!({
            "toolCallId": "c",
            "kind": "execute",
            "title": "`rm -rf build`",
            "rawInput": {
                "command": "rm -rf build",
                "description": "Remove the build directory",
                "timeout": 1000,
                "dangerouslyDisableSandbox": true,
            },
            "content": [text("Remove the build directory")],
        })),
        Description {
            title: "`rm -rf build`".to_owned(),
            subject: ExternalSubject::Command("rm -rf build".to_owned()),
            note: "Remove the build directory\ndangerouslyDisableSandbox: true".to_owned(),
        }
    );
    // The description stands in for a note the request lacks.
    let description = described(json!({
        "toolCallId": "c",
        "kind": "execute",
        "rawInput": { "command": "ls", "description": "List files" },
    }));
    assert_eq!(description.note, "List files");
    assert_eq!(description.title, "ls");
}

#[test]
fn only_a_call_without_input_is_a_command_by_its_title() {
    let by_title = described(json!({ "toolCallId": "c", "kind": "execute", "title": "ls -l" }));
    assert_eq!(
        by_title.subject,
        ExternalSubject::Command("ls -l".to_owned())
    );

    let approval = described(json!({
        "toolCallId": "c",
        "kind": "execute",
        "title": "MCP tool call approval",
        "rawInput": { "serverName": "slack", "description": "Allow?", "schema": null },
    }));
    assert_eq!(approval.title, "MCP tool call approval");
    assert_eq!(
        approval.subject,
        ExternalSubject::Input("description: Allow?\nserverName: slack".to_owned())
    );
}

#[test]
fn an_edit_shows_its_changes_or_else_its_files() {
    let changes = described(json!({
        "toolCallId": "c",
        "kind": "edit",
        "title": "Edit a.rs",
        "rawInput": { "file_path": "/a.rs", "old_string": "a", "new_string": "b" },
        "content": [{ "type": "diff", "path": "/a.rs", "oldText": "a", "newText": "b" }],
    }));
    assert_eq!(
        changes.subject,
        ExternalSubject::Files(vec![ExternalFileChange {
            path: "/a.rs".to_owned(),
            texts: Some((Some("a".to_owned()), "b".to_owned())),
        }])
    );

    let file = |path: &str| ExternalFileChange {
        path: path.to_owned(),
        texts: None,
    };
    let files = described(json!({
        "toolCallId": "c",
        "kind": "edit",
        "title": "Edit files",
        "locations": [{ "path": "/a.rs" }, { "path": "/b.rs" }],
    }));
    assert_eq!(
        files.subject,
        ExternalSubject::Files(vec![file("/a.rs"), file("/b.rs")])
    );
}

#[test]
fn a_plan_shows_once() {
    let plan = "# Plan\n\n1. Read";
    assert_eq!(
        described(json!({
            "toolCallId": "c",
            "kind": "switch_mode",
            "title": "Ready to code?",
            "rawInput": { "plan": plan },
            "content": [text(plan)],
        })),
        Description {
            title: "Ready to code?".to_owned(),
            subject: ExternalSubject::Plan(plan.to_owned()),
            note: String::new(),
        }
    );
}

#[test]
fn a_bare_request_still_says_something() {
    assert_eq!(
        described(json!({ "toolCallId": "c" })),
        Description {
            title: "Tool call".to_owned(),
            subject: ExternalSubject::Input(String::new()),
            note: String::new(),
        }
    );
}
