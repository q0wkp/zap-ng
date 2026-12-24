// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Reads out of an ACP permission request what the user is shown of it.
use serde_json::Value;

use super::mapping::{COMMAND_KEYS, command_in_input, diffs, path_from_raw_input};
use super::protocol::{ToolCallContent, ToolCallFields, ToolKind};
use crate::ai::blocklist::{ExternalFileChange, ExternalSubject};

/// What a permission request is about, for the user to read.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Description {
    pub title: String,
    pub subject: ExternalSubject,
    pub note: String,
}

/// Input of a command that says nothing the user decides by.
const UNREMARKABLE_COMMAND_INPUT: &[&str] = &["description", "timeout", "cwd"];

/// The command `call` asks to run. Only a call without any input is taken by its title, since
/// some agents report other tools as `execute` too.
pub(super) fn shown_command(call: &ToolCallFields) -> Option<String> {
    if !matches!(call.kind, None | Some(ToolKind::Execute)) {
        return None;
    }
    command_in_input(call.raw_input.as_ref()).or_else(|| {
        let has_input = call.raw_input.as_ref().is_some_and(|input| match input {
            Value::Object(fields) => !fields.is_empty(),
            Value::Null => false,
            _ => true,
        });
        call.title
            .clone()
            .filter(|title| call.kind.is_some() && !has_input && !title.is_empty())
    })
}

/// Describes the call `call`, which holds everything the agent has reported of it. `note` is
/// what it said in the request itself, and `mcp_arguments` the arguments of a call to a known MCP
/// server, whose title names the server and the tool.
pub(super) fn describe(
    call: &ToolCallFields,
    note: String,
    mcp_arguments: Option<Option<Value>>,
) -> Description {
    let title = [&call.title, &call.name]
        .into_iter()
        .flatten()
        .find(|title| !title.trim().is_empty())
        .cloned()
        .or_else(|| shown_command(call))
        .unwrap_or_else(|| "Tool call".to_owned());
    let input = call.raw_input.as_ref();
    let mut note = note;
    let subject = if let Some(arguments) = mcp_arguments {
        ExternalSubject::Input(input_lines(arguments.as_ref(), &[]))
    } else if let Some(command) = shown_command(call) {
        if note.is_empty()
            && let Some(description) = input
                .and_then(|input| input.get("description"))
                .and_then(Value::as_str)
        {
            note = description.to_owned();
        }
        let mut skipped = COMMAND_KEYS.to_vec();
        skipped.extend(UNREMARKABLE_COMMAND_INPUT);
        let rest = input
            .filter(|input| input.is_object())
            .map(|input| input_lines(Some(input), &skipped))
            .unwrap_or_default();
        if !rest.is_empty() {
            if !note.is_empty() {
                note.push('\n');
            }
            note.push_str(&rest);
        }
        ExternalSubject::Command(command)
    } else if let Some(plan) = input
        .and_then(|input| input.get("plan"))
        .and_then(Value::as_str)
        .filter(|plan| !plan.trim().is_empty())
    {
        ExternalSubject::Plan(plan.to_owned())
    } else {
        let changes = file_changes(call);
        if changes.is_empty() {
            ExternalSubject::Input(input_lines(input, &[]))
        } else {
            ExternalSubject::Files(changes)
        }
    };
    let repeats_subject = match &subject {
        ExternalSubject::Plan(shown) | ExternalSubject::Input(shown) => shown.contains(note.trim()),
        ExternalSubject::Command(_) | ExternalSubject::Files(_) => false,
    };
    if repeats_subject {
        note.clear();
    }
    Description {
        title,
        subject,
        note,
    }
}

/// What the agent says in the content of a call, without the diffs.
pub(super) fn note_of(call: &ToolCallFields) -> String {
    call.content
        .iter()
        .flatten()
        .filter_map(|item| match item {
            ToolCallContent::Content { content } => Some(content.as_text().trim().to_owned()),
            ToolCallContent::Diff { .. }
            | ToolCallContent::Terminal { .. }
            | ToolCallContent::Unsupported => None,
        })
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The files the call changes, with the changes where the agent reported them.
fn file_changes(call: &ToolCallFields) -> Vec<ExternalFileChange> {
    let changes: Vec<_> = diffs(call.content.as_deref())
        .into_iter()
        .map(|(path, old, new)| ExternalFileChange {
            path,
            texts: Some((old, new)),
        })
        .collect();
    if !changes.is_empty()
        || !matches!(
            call.kind,
            Some(ToolKind::Edit | ToolKind::Delete | ToolKind::Move)
        )
    {
        return changes;
    }
    let mut paths: Vec<String> = call
        .locations
        .iter()
        .flatten()
        .map(|location| location.path.clone())
        .filter(|path| !path.is_empty())
        .collect();
    if paths.is_empty() {
        paths.extend(path_from_raw_input(call.raw_input.as_ref()));
    }
    paths.dedup();
    paths
        .into_iter()
        .map(|path| ExternalFileChange { path, texts: None })
        .collect()
}

/// A tool's input, one parameter to a line, without those named in `skipped` and the empty ones.
fn input_lines(input: Option<&Value>, skipped: &[&str]) -> String {
    let as_text = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    match input {
        None | Some(Value::Null) => String::new(),
        Some(Value::Object(fields)) => fields
            .iter()
            .filter(|(key, value)| !value.is_null() && !skipped.contains(&key.as_str()))
            .map(|(key, value)| format!("{key}: {}", as_text(value)))
            .collect::<Vec<_>>()
            .join("\n"),
        Some(other) => as_text(other),
    }
}

#[cfg(test)]
#[path = "question_tests.rs"]
mod tests;
