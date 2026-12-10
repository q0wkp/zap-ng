//! The `tool_input` object for the tool events: the action's arguments as the model gave them, one
//! hand-written JSON view per `AIAgentActionType`. Where Warp's action maps onto one of Cursor's
//! tools, the view uses Cursor's field names (`file_path`, `old_string`, `new_string`, and the
//! MCP arguments as the whole input) so a script written for Cursor reads it unchanged.

use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{insert_some, range_view, serialized};
use crate::agent::FileLocations;
use crate::agent::action::{
    AIAgentActionType, AIAgentPtyWriteMode, CommentSide, FileEdit, InsertReviewComment,
    ShellCommandDelay, SuggestPromptRequest,
};
use crate::diff_validation::ParsedDiff;
use crate::hooks::adapters::cursor::parts::ToolPart;
use crate::hooks::model::HookEnvelope;
use crate::skills::SkillReference;

/// The `tool_input` object for one part of an action: Cursor's single-file `Read` shape for one
/// file of a read, the edits of one file for a split edit batch, and the whole action's input
/// otherwise.
pub(super) fn part_tool_input(part: &ToolPart<'_>, envelope: &HookEnvelope) -> Value {
    match part {
        ToolPart::Whole(action) => tool_input(action, envelope),
        ToolPart::ReadFile(location) => read_file_input(location),
        ToolPart::EditFile { file, title, edits } => {
            let mut fields = Map::new();
            insert_some(&mut fields, "file_path", *file);
            insert_some(&mut fields, "title", *title);
            fields.insert(
                "edits".to_owned(),
                Value::Array(edits.iter().map(|edit| file_edit_view(edit)).collect()),
            );
            Value::Object(fields)
        }
    }
}

fn read_file_input(location: &FileLocations) -> Value {
    json!({
        "file_path": location.name,
        "lines": location.lines.iter().map(range_view).collect::<Vec<_>>(),
    })
}

/// The `tool_input` object for `preToolUse` and the post-tool events: the action's arguments as
/// the model gave them. Shell commands carry the working directory beside the command, as
/// Cursor's example does.
pub(super) fn tool_input(action: &AIAgentActionType, envelope: &HookEnvelope) -> Value {
    match action {
        AIAgentActionType::RequestCommandOutput {
            command,
            is_read_only,
            is_risky,
            wait_until_completion,
            uses_pager,
            rationale,
            citations: _,
        } => {
            let mut fields = Map::new();
            fields.insert("command".to_owned(), json!(command));
            if let Some(cwd) = &envelope.cwd {
                fields.insert("cwd".to_owned(), json!(cwd.to_string_lossy()));
            }
            insert_some(&mut fields, "is_read_only", *is_read_only);
            insert_some(&mut fields, "is_risky", *is_risky);
            fields.insert(
                "wait_until_completion".to_owned(),
                json!(wait_until_completion),
            );
            insert_some(&mut fields, "uses_pager", *uses_pager);
            insert_some(&mut fields, "rationale", rationale.as_deref());
            Value::Object(fields)
        }
        AIAgentActionType::WriteToLongRunningShellCommand {
            block_id,
            input,
            mode,
        } => json!({
            "block_id": serialized("block_id", block_id),
            "input": String::from_utf8_lossy(input),
            "mode": match mode {
                AIAgentPtyWriteMode::Raw => "raw",
                AIAgentPtyWriteMode::Line => "line",
                AIAgentPtyWriteMode::Block => "block",
            },
        }),
        AIAgentActionType::ReadFiles(request) => json!({
            "files": request
                .locations
                .iter()
                .map(|location| json!({
                    "path": location.name,
                    "lines": location.lines.iter().map(range_view).collect::<Vec<_>>(),
                }))
                .collect::<Vec<_>>(),
        }),
        AIAgentActionType::RequestFileEdits { file_edits, title } => {
            let mut fields = Map::new();
            insert_some(&mut fields, "file_path", single_file(file_edits));
            insert_some(&mut fields, "title", title.as_deref());
            fields.insert(
                "edits".to_owned(),
                Value::Array(file_edits.iter().map(file_edit_view).collect()),
            );
            Value::Object(fields)
        }
        AIAgentActionType::Grep { queries, path } => json!({ "queries": queries, "path": path }),
        AIAgentActionType::FileGlob { patterns, path } => {
            let mut fields = Map::new();
            fields.insert("patterns".to_owned(), json!(patterns));
            insert_some(&mut fields, "path", path.as_deref());
            Value::Object(fields)
        }
        AIAgentActionType::FileGlobV2 {
            patterns,
            search_dir,
        } => {
            let mut fields = Map::new();
            fields.insert("patterns".to_owned(), json!(patterns));
            insert_some(&mut fields, "search_dir", search_dir.as_deref());
            Value::Object(fields)
        }
        AIAgentActionType::ReadMCPResource {
            server_id: _,
            name,
            uri,
        } => {
            let mut fields = Map::new();
            fields.insert("name".to_owned(), json!(name));
            insert_some(&mut fields, "uri", uri.as_deref());
            Value::Object(fields)
        }
        // The server is named beside `tool_input` (see [`mcp_server_id`]), so the input is the
        // tool's own arguments, as a script that reads a parameter out of it expects.
        AIAgentActionType::CallMCPTool {
            server_id: _,
            name: _,
            input,
        } => input.clone(),
        AIAgentActionType::SuggestNewConversation { message_id } => {
            json!({ "message_id": message_id })
        }
        AIAgentActionType::SuggestPrompt(request) => match request {
            SuggestPromptRequest::UnitTestsSuggestion {
                query,
                title,
                description,
            } => json!({
                "kind": "unit_tests_suggestion",
                "query": query,
                "title": title,
                "description": description,
            }),
            SuggestPromptRequest::PromptSuggestion { prompt, label } => {
                let mut fields = Map::new();
                fields.insert("kind".to_owned(), json!("prompt_suggestion"));
                fields.insert("prompt".to_owned(), json!(prompt));
                insert_some(&mut fields, "label", label.as_deref());
                Value::Object(fields)
            }
        },
        AIAgentActionType::OpenCodeReview => json!({}),
        AIAgentActionType::ReadDocuments(request) => json!({
            "document_ids": request
                .document_ids
                .iter()
                .map(|id| id.to_string())
                .collect::<Vec<_>>(),
        }),
        AIAgentActionType::EditDocuments(request) => json!({
            "diffs": request
                .diffs
                .iter()
                .map(|diff| json!({
                    "document_id": diff.document_id.to_string(),
                    "search": diff.search,
                    "replace": diff.replace,
                }))
                .collect::<Vec<_>>(),
        }),
        AIAgentActionType::CreateDocuments(request) => json!({
            "documents": request
                .documents
                .iter()
                .map(|document| json!({ "title": document.title, "content": document.content }))
                .collect::<Vec<_>>(),
        }),
        AIAgentActionType::ReadShellCommandOutput { block_id, delay } => {
            let mut fields = Map::new();
            fields.insert("block_id".to_owned(), serialized("block_id", block_id));
            let delay = delay.as_ref().map(|delay| match delay {
                ShellCommandDelay::Duration(duration) => {
                    json!({ "seconds": duration.as_secs_f64() })
                }
                ShellCommandDelay::OnCompletion => json!("on_completion"),
            });
            insert_some(&mut fields, "delay", delay);
            Value::Object(fields)
        }
        AIAgentActionType::InsertCodeReviewComments {
            repo_path,
            comments,
            base_branch,
        } => {
            let mut fields = Map::new();
            fields.insert("repo_path".to_owned(), json!(repo_path.to_string_lossy()));
            insert_some(&mut fields, "base_branch", base_branch.as_deref());
            fields.insert(
                "comments".to_owned(),
                Value::Array(comments.iter().map(review_comment_view).collect()),
            );
            Value::Object(fields)
        }
        AIAgentActionType::ReadSkill(request) => match &request.skill {
            SkillReference::Path(path) => {
                json!({ "file_path": path.display_path(), "skill": true })
            }
            SkillReference::BundledSkillId(id) => json!({ "bundled_skill_id": id }),
        },
        AIAgentActionType::TransferShellCommandControlToUser { reason } => {
            json!({ "reason": reason })
        }
        AIAgentActionType::AskUserQuestion { questions } => {
            json!({ "questions": serialized("questions", questions) })
        }
    }
}

/// The MCP server an action addresses, which the tool events name beside `tool_input` as
/// `mcp_server_id`. Only the MCP actions have one.
pub(super) fn mcp_server_id(action: &AIAgentActionType) -> Option<Uuid> {
    match action {
        AIAgentActionType::CallMCPTool { server_id, .. }
        | AIAgentActionType::ReadMCPResource { server_id, .. } => *server_id,
        AIAgentActionType::RequestCommandOutput { .. }
        | AIAgentActionType::WriteToLongRunningShellCommand { .. }
        | AIAgentActionType::ReadShellCommandOutput { .. }
        | AIAgentActionType::TransferShellCommandControlToUser { .. }
        | AIAgentActionType::ReadFiles(_)
        | AIAgentActionType::RequestFileEdits { .. }
        | AIAgentActionType::Grep { .. }
        | AIAgentActionType::FileGlob { .. }
        | AIAgentActionType::FileGlobV2 { .. }
        | AIAgentActionType::SuggestNewConversation { .. }
        | AIAgentActionType::SuggestPrompt(_)
        | AIAgentActionType::OpenCodeReview
        | AIAgentActionType::ReadDocuments(_)
        | AIAgentActionType::EditDocuments(_)
        | AIAgentActionType::CreateDocuments(_)
        | AIAgentActionType::InsertCodeReviewComments { .. }
        | AIAgentActionType::ReadSkill(_)
        | AIAgentActionType::AskUserQuestion { .. } => None,
    }
}

/// The one file a batch of edits touches, when every edit names the same file. Cursor's `Write`
/// and `Delete` edit one file, so a script reads the path from `file_path`.
fn single_file(file_edits: &[FileEdit]) -> Option<&str> {
    let mut files = file_edits.iter().map(FileEdit::file);
    let first = files.next()??;
    files.all(|file| file == Some(first)).then_some(first)
}

fn file_edit_view(edit: &FileEdit) -> Value {
    match edit {
        FileEdit::Edit(ParsedDiff::StrReplaceEdit {
            file,
            search,
            replace,
        }) => json!({
            "kind": "edit",
            "file_path": file,
            "old_string": search,
            "new_string": replace,
        }),
        FileEdit::Edit(ParsedDiff::V4AEdit {
            file,
            move_to,
            hunks,
        }) => json!({
            "kind": "edit",
            "file_path": file,
            "move_to": move_to,
            "hunks": serialized("hunks", hunks),
        }),
        FileEdit::Create {
            file,
            content,
            allow_overwrite,
        } => json!({
            "kind": "create",
            "file_path": file,
            "content": content,
            "allow_overwrite": allow_overwrite,
        }),
        FileEdit::Delete { file } => json!({ "kind": "delete", "file_path": file }),
    }
}

fn review_comment_view(comment: &InsertReviewComment) -> Value {
    let mut fields = Map::new();
    fields.insert("comment_id".to_owned(), json!(comment.comment_id));
    fields.insert("author".to_owned(), json!(comment.author));
    fields.insert(
        "last_modified_timestamp".to_owned(),
        json!(comment.last_modified_timestamp),
    );
    fields.insert("comment_body".to_owned(), json!(comment.comment_body));
    insert_some(
        &mut fields,
        "parent_comment_id",
        comment.parent_comment_id.as_deref(),
    );
    insert_some(&mut fields, "html_url", comment.html_url.as_deref());
    if let Some(location) = &comment.comment_location {
        let mut location_fields = Map::new();
        location_fields.insert(
            "relative_file_path".to_owned(),
            json!(location.relative_file_path),
        );
        if let Some(line) = &location.line {
            let side = line.side.map(|side| match side {
                CommentSide::Right => "right",
                CommentSide::Left => "left",
            });
            let mut line_fields = Map::new();
            line_fields.insert(
                "comment_line_range".to_owned(),
                range_view(&line.comment_line_range),
            );
            line_fields.insert(
                "diff_hunk_line_range".to_owned(),
                range_view(&line.diff_hunk_line_range),
            );
            line_fields.insert("diff_hunk_text".to_owned(), json!(line.diff_hunk_text));
            insert_some(&mut line_fields, "side", side);
            location_fields.insert("line".to_owned(), Value::Object(line_fields));
        }
        fields.insert("location".to_owned(), Value::Object(location_fields));
    }
    Value::Object(fields)
}
