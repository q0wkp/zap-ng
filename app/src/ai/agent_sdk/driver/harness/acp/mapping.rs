//! Translates ACP `session/update` notifications for one prompt turn into the MAA
//! `ClientAction`s the native conversation model understands.
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use prost_types::FieldMask;
use serde_json::Value;
use uuid::Uuid;
use warp_multi_agent_api::client_action::{
    AddMessagesToTask, AppendToMessageContent, CreateTask, UpdateTaskMessage,
};
use warp_multi_agent_api::message::tool_call::apply_file_diffs::v4a_file_update::Hunk;
use warp_multi_agent_api::message::tool_call::apply_file_diffs::{
    DeleteFile, FileDiff, NewFile, V4aFileUpdate,
};
use warp_multi_agent_api::message::tool_call::read_files::File as ReadFilesFile;
use warp_multi_agent_api::message::tool_call::{
    ApplyFileDiffs, CallMcpTool, ReadFiles, RunShellCommand, Tool,
};
use warp_multi_agent_api::message::tool_call_result::Result as ToolResult;
use warp_multi_agent_api::message::update_todos::Operation as TodoOperation;
use warp_multi_agent_api::message::{
    AgentOutput, AgentReasoning, Message as MessageKind, ToolCall, ToolCallResult, UpdateTodos,
    UserQuery,
};
use warp_multi_agent_api::{
    ApplyFileDiffsResult, CallMcpToolResult, ClientAction, CreateTodoList, FileContent,
    FileContentLineRange, MarkTodosCompleted, McpServerIdentity, Message, ReadFilesResult,
    RunShellCommandResult, ShellCommandFinished, Task, TodoItem, apply_file_diffs_result,
    call_mcp_tool_result, client_action, read_files_result, run_shell_command_result,
};

use super::mcp_projection::{self, KnownMcpServers};
use super::protocol::{
    PlanEntry, SessionUpdate, ToolCallContent, ToolCallFields, ToolCallLocation, ToolCallStatus,
    ToolKind,
};
use super::question::{Description, describe, note_of, shown_command};
use crate::ai::agent::api::serde_json_to_prost;
use crate::ai::agent_providers::tools::text_to_store;
use crate::ai::blocklist::new_external_action_id;

const AGENT_OUTPUT_TEXT_PATH: &str = "agent_output.text";
const AGENT_REASONING_TEXT_PATH: &str = "agent_reasoning.reasoning";
const TOOL_CALL_PATH: &str = "tool_call";

#[derive(Clone, Copy, PartialEq, Eq)]
enum StreamKind {
    Output,
    Thought,
}

struct OpenMessage {
    kind: StreamKind,
    acp_message_id: Option<String>,
    message_id: String,
}

/// The MAA tool an ACP tool call is presented as. Decided once when the call is announced, so
/// the call and its result always agree; see [`ToolProjection::for_call`].
#[derive(Clone, Debug, PartialEq)]
enum ToolProjection {
    /// A call to one of the MCP servers the agent was given, presented as the native agent's
    /// own MCP calls are: the installation id as `server_id` and the server's identity stamped
    /// on.
    Mcp {
        server_id: String,
        name: String,
        args: prost_types::Struct,
        identity: McpServerIdentity,
    },
    Shell {
        command: String,
    },
    /// The agent's edits of files. Empty while the agent has not said which files it edits.
    FileEdits {
        changes: Vec<FileChange>,
    },
    ReadFiles {
        path: String,
        line_range: Option<FileContentLineRange>,
    },
    /// Everything else is shown as an opaque tool call with the agent's raw input as its
    /// arguments. `search` deliberately lands here: `GrepResult` needs structured per-line
    /// matches, and ACP search output is free text whose shape differs per agent.
    Generic {
        name: String,
        args: prost_types::Struct,
    },
}

/// One place an agent changes in a file, or what it does to the whole file.
#[derive(Clone, Debug, PartialEq)]
enum FileChange {
    Create {
        path: String,
        text: String,
    },
    Delete {
        path: String,
        text: String,
    },
    /// Moves the file, and changes a place in it unless the texts are the same.
    Move {
        from: String,
        to: String,
        old_text: String,
        new_text: String,
    },
    /// Both texts are empty when the agent named the file without saying what changes.
    Edit {
        path: String,
        old_text: String,
        new_text: String,
    },
}

impl FileChange {
    fn path(&self) -> &str {
        match self {
            Self::Create { path, .. } | Self::Delete { path, .. } | Self::Edit { path, .. } => path,
            Self::Move { to, .. } => to,
        }
    }
}

impl ToolProjection {
    fn for_call(call: &ToolCallFields, title: &str, mcp_servers: &KnownMcpServers) -> Self {
        let kind = call.kind;
        let raw_input = call.raw_input.as_ref();
        // Decided before the shell projection: an adapter may report an MCP call as `execute`
        // with the invocation's name as its title, which would otherwise read as a command.
        if let Some(mcp) = mcp_servers.recognize(call) {
            return Self::Mcp {
                server_id: mcp.server.installation_id.to_string(),
                name: mcp.tool,
                args: generic_args(mcp.args.as_ref()),
                identity: mcp.server.identity(),
            };
        }
        if let Some(command) = command_from_raw_input(raw_input, kind, title) {
            return Self::Shell { command };
        }
        if kind == Some(ToolKind::Edit) {
            return Self::FileEdits {
                changes: file_changes(call),
            };
        }
        if kind == Some(ToolKind::Read)
            && let Some(path) = path_from_raw_input(raw_input)
        {
            return Self::ReadFiles {
                path,
                line_range: line_range_from_raw_input(raw_input),
            };
        }
        Self::Generic {
            name: mcp_tool_name(kind, title),
            args: generic_args(raw_input),
        }
    }

    fn tool(&self, title: &str) -> Tool {
        match self {
            Self::Mcp {
                server_id,
                name,
                args,
                identity,
            } => Tool::CallMcpTool(CallMcpTool {
                name: name.clone(),
                args: Some(args.clone()),
                server_id: server_id.clone(),
                server_identity: Some(identity.clone()),
            }),
            Self::Shell { command } => Tool::RunShellCommand(RunShellCommand {
                command: command.clone(),
                ..Default::default()
            }),
            Self::FileEdits { changes } => Tool::ApplyFileDiffs(apply_file_diffs(title, changes)),
            Self::ReadFiles { path, line_range } => Tool::ReadFiles(ReadFiles {
                files: vec![ReadFilesFile {
                    name: path.clone(),
                    line_ranges: line_range.iter().copied().collect(),
                }],
            }),
            Self::Generic { name, args } => Tool::CallMcpTool(CallMcpTool {
                name: name.clone(),
                args: Some(args.clone()),
                ..Default::default()
            }),
        }
    }

    /// What a call of this kind has put out. The diffs of an edit are what it does, not what it
    /// says.
    fn output_text(
        &self,
        content: Option<&[ToolCallContent]>,
        raw_output: Option<&Value>,
    ) -> String {
        if !matches!(self, Self::FileEdits { .. }) {
            return tool_output_text(content, raw_output);
        }
        let text: Vec<_> = content
            .unwrap_or_default()
            .iter()
            .filter(|item| matches!(item, ToolCallContent::Content { .. }))
            .cloned()
            .collect();
        let output = tool_output_text(Some(&text), raw_output);
        // Claude Code's adapter fences an error, which here is shown as it stands.
        let trimmed = output.trim();
        trimmed
            .strip_prefix("```")
            .and_then(|rest| rest.strip_suffix("```"))
            .map_or(trimmed, str::trim)
            .to_owned()
    }

    fn result(
        &self,
        action_id: &str,
        output: String,
        raw_output: Option<&Value>,
        failed: bool,
    ) -> ToolResult {
        match self {
            // The MCP result itself, when the adapter passed it through, is more faithful than
            // the content rendered from it.
            Self::Mcp { .. } => match mcp_projection::outcome(raw_output) {
                Some(Err(message)) => mcp_error(message),
                // An adapter may pass through only the result's content, leaving the call's
                // status as the one sign that the text is an error.
                Some(Ok(text)) if failed => mcp_error(text),
                Some(Ok(text)) => mcp_success(text),
                None if failed => mcp_error(output),
                None => mcp_success(output),
            },
            Self::Shell { command } => {
                let exit_code = i32::from(failed);
                #[allow(deprecated)]
                ToolResult::RunShellCommand(RunShellCommandResult {
                    command: command.clone(),
                    output: output.clone(),
                    exit_code,
                    result: Some(run_shell_command_result::Result::CommandFinished(
                        ShellCommandFinished {
                            output,
                            exit_code,
                            command_id: action_id.to_owned(),
                            start_ts: None,
                            finish_ts: None,
                        },
                    )),
                })
            }
            Self::FileEdits { changes } => {
                let result = if failed {
                    apply_file_diffs_result::Result::Error(apply_file_diffs_result::Error {
                        message: output,
                    })
                } else {
                    // `updated_files_v2` carries whole files. A new file's text is exactly
                    // that; a hunk edit only tells us the replaced span, so the result names no
                    // files rather than passing the span off as the file.
                    let updated_files_v2 = changes
                        .iter()
                        .filter_map(|change| match change {
                            FileChange::Create { path, text } => {
                                Some(apply_file_diffs_result::success::UpdatedFileContent {
                                    file: Some(FileContent {
                                        file_path: path.clone(),
                                        content: text.clone(),
                                        line_range: None,
                                    }),
                                    was_edited_by_user: false,
                                })
                            }
                            FileChange::Delete { .. }
                            | FileChange::Move { .. }
                            | FileChange::Edit { .. } => None,
                        })
                        .collect();
                    apply_file_diffs_result::Result::Success(apply_file_diffs_result::Success {
                        updated_files_v2,
                        ..Default::default()
                    })
                };
                ToolResult::ApplyFileDiffs(ApplyFileDiffsResult {
                    result: Some(result),
                })
            }
            Self::ReadFiles { path, line_range } => {
                let result = if failed {
                    read_files_result::Result::Error(read_files_result::Error { message: output })
                } else {
                    read_files_result::Result::TextFilesSuccess(
                        read_files_result::TextFilesSuccess {
                            files: vec![FileContent {
                                file_path: path.clone(),
                                content: output,
                                line_range: *line_range,
                            }],
                            failed_reads: Vec::new(),
                        },
                    )
                };
                ToolResult::ReadFiles(ReadFilesResult {
                    result: Some(result),
                })
            }
            Self::Generic { .. } if failed => mcp_error(output),
            Self::Generic { .. } => mcp_success(output),
        }
    }
}

/// The call that shows `changes`. A deleted file's text goes along as a diff that empties it,
/// since the call has no other place for it.
fn apply_file_diffs(title: &str, changes: &[FileChange]) -> ApplyFileDiffs {
    let mut call = ApplyFileDiffs {
        summary: title.to_owned(),
        ..Default::default()
    };
    for change in changes {
        match change {
            FileChange::Create { path, text } => call.new_files.push(NewFile {
                file_path: path.clone(),
                content: text.clone(),
                allow_overwrite: true,
            }),
            FileChange::Delete { path, text } => {
                call.deleted_files.push(DeleteFile {
                    file_path: path.clone(),
                });
                if !text.is_empty() {
                    call.diffs.push(FileDiff {
                        file_path: path.clone(),
                        search: text.clone(),
                        replace: String::new(),
                    });
                }
            }
            FileChange::Move {
                from,
                to,
                old_text,
                new_text,
            } => {
                let index = call
                    .v4a_updates
                    .iter()
                    .position(|update| update.file_path == *from && update.move_to == *to)
                    .unwrap_or_else(|| {
                        call.v4a_updates.push(V4aFileUpdate {
                            file_path: from.clone(),
                            move_to: to.clone(),
                            hunks: Vec::new(),
                        });
                        call.v4a_updates.len() - 1
                    });
                if old_text != new_text {
                    call.v4a_updates[index].hunks.push(Hunk {
                        old: old_text.clone(),
                        new: new_text.clone(),
                        ..Default::default()
                    });
                }
            }
            FileChange::Edit {
                path,
                old_text,
                new_text,
            } => call.diffs.push(FileDiff {
                file_path: path.clone(),
                search: old_text.clone(),
                replace: new_text.clone(),
            }),
        }
    }
    call
}

/// What an edit changes, from everything the agent has reported of it.
fn file_changes(call: &ToolCallFields) -> Vec<FileChange> {
    let mut locations: Vec<&str> = call
        .locations
        .iter()
        .flatten()
        .map(|location| location.path.as_str())
        .filter(|path| !path.is_empty())
        .collect();
    let mut seen = HashSet::new();
    locations.retain(|path| seen.insert(*path));

    let diffs: Vec<_> = call
        .content
        .iter()
        .flatten()
        .filter_map(|item| match item {
            ToolCallContent::Diff {
                path,
                old_text,
                new_text,
                meta,
            } => {
                let kind = meta.as_ref().and_then(|meta| meta.kind.as_ref()?.as_str());
                Some((path, old_text, new_text, kind))
            }
            ToolCallContent::Content { .. }
            | ToolCallContent::Terminal { .. }
            | ToolCallContent::Unsupported => None,
        })
        .collect();
    let has_diff = |path: &str| diffs.iter().any(|(changed, ..)| *changed == path);
    // Codex reports the diff of a moved file under its new path alone. The old one stands right
    // before that among the locations, with no diff of its own.
    let moved_from = |to: &str| {
        let index = locations.iter().position(|path| *path == to)?;
        let from = *locations.get(index.checked_sub(1)?)?;
        (!has_diff(from)).then_some(from)
    };

    let mut accounted_for = HashSet::new();
    let mut changes = Vec::new();
    for (path, old_text, new_text, kind) in &diffs {
        accounted_for.insert(path.as_str());
        let from = (*kind == Some("update"))
            .then(|| moved_from(path))
            .flatten();
        changes.push(match (kind, old_text) {
            (Some("delete"), old_text) => FileChange::Delete {
                path: path.to_string(),
                text: old_text.as_deref().unwrap_or_default().to_owned(),
            },
            (Some("add"), _) | (None, None) => FileChange::Create {
                path: path.to_string(),
                text: new_text.to_string(),
            },
            (_, old_text) => {
                let old_text = old_text.as_deref().unwrap_or_default().to_owned();
                let new_text = new_text.to_string();
                match from {
                    Some(from) => {
                        accounted_for.insert(from);
                        FileChange::Move {
                            from: from.to_owned(),
                            to: path.to_string(),
                            old_text,
                            new_text,
                        }
                    }
                    None => FileChange::Edit {
                        path: path.to_string(),
                        old_text,
                        new_text,
                    },
                }
            }
        });
    }
    // A diff too large to send leaves only the file's name.
    let named = match (locations.is_empty(), diffs.is_empty()) {
        (true, true) => path_from_raw_input(call.raw_input.as_ref()),
        _ => None,
    };
    let unexplained = locations
        .iter()
        .filter(|path| !accounted_for.contains(*path))
        .map(|path| path.to_string());
    changes.extend(unexplained.chain(named).map(|path| FileChange::Edit {
        path,
        old_text: String::new(),
        new_text: String::new(),
    }));
    changes
}

/// Whether Claude Code's adapter says in `content` that a file it first reported as new was
/// there before and is too large to diff.
fn is_overwrite_note(content: Option<&[ToolCallContent]>, path: &str) -> bool {
    let start = format!("Updated `{path}`");
    content.unwrap_or_default().iter().any(|item| match item {
        ToolCallContent::Content { content } => content.as_text().starts_with(&start),
        ToolCallContent::Diff { .. }
        | ToolCallContent::Terminal { .. }
        | ToolCallContent::Unsupported => false,
    })
}

fn mcp_error(message: String) -> ToolResult {
    ToolResult::CallMcpTool(CallMcpToolResult {
        result: Some(call_mcp_tool_result::Result::Error(
            call_mcp_tool_result::Error { message },
        )),
    })
}

fn mcp_success(text: String) -> ToolResult {
    ToolResult::CallMcpTool(CallMcpToolResult {
        result: Some(call_mcp_tool_result::Result::Success(
            call_mcp_tool_result::Success {
                results: vec![call_mcp_tool_result::success::Result {
                    result: Some(call_mcp_tool_result::success::result::Result::Text(
                        call_mcp_tool_result::success::result::Text { text },
                    )),
                }],
            },
        )),
    })
}

struct ToolCallState {
    /// The id the conversation sees. Minted here rather than reusing the agent's `toolCallId`:
    /// the action model indexes results by id across conversations, and agents are free to
    /// reuse their ids across turns.
    action_id: String,
    /// The id of the conversation message announcing the call.
    message_id: String,
    /// The request stream that message is in.
    request_id: String,
    kind: Option<ToolKind>,
    title: String,
    projection: ToolProjection,
    output: String,
    /// The latest `rawOutput` the agent attached to the call.
    raw_output: Option<Value>,
    /// What the agent has reported of the call's input, for a permission request that only names
    /// the call.
    reported: ToolCallFields,
    has_result: bool,
    /// The result says that the call was given up, so nothing reported later is shown.
    is_cancelled: bool,
    /// The conversation's message does not show the latest [`Self::projection`] yet.
    is_stale: bool,
}

impl ToolCallState {
    /// The result that says the call was given up.
    fn cancelled_result(&self) -> ToolCallResult {
        let result = match &self.projection {
            // While a conversation runs, `Cancel` tells nobody which kind of call it answers, so
            // it leaves the edit's row as it is.
            ToolProjection::FileEdits { .. } => {
                ToolResult::ApplyFileDiffs(ApplyFileDiffsResult { result: None })
            }
            ToolProjection::Mcp { .. }
            | ToolProjection::Shell { .. }
            | ToolProjection::ReadFiles { .. }
            | ToolProjection::Generic { .. } => ToolResult::Cancel(()),
        };
        ToolCallResult {
            tool_call_id: self.action_id.clone(),
            context: None,
            result: Some(result),
        }
    }
}

/// A call readied to be put to the user.
pub(super) struct AskedCall {
    /// What makes the conversation show it.
    pub events: Vec<TurnEvent>,
    /// The id the conversation knows the call by.
    pub action_id: String,
    pub description: Description,
}

/// A `think` tool call streamed as reasoning rather than shown as a tool. Agents tend to resend
/// the whole thought on each update, so the text already emitted is kept to append only what is
/// new.
struct ThoughtState {
    emitted: String,
    finished: bool,
}

/// Output of the mapper for one ACP update, in order.
#[derive(Debug)]
pub(super) enum TurnEvent {
    Actions(Vec<ClientAction>),
    /// The current request stream must be finished and a new one opened before the following
    /// events are applied. Mirrors MAA, where tool calls end a stream and their results arrive
    /// in the next request, so a stream that ends without actions settles the conversation.
    SegmentBoundary,
    /// Replaces a tool call announced in a stream that is finished, which no action of the
    /// current stream reaches.
    AmendToolCall(Box<Message>),
}

pub(super) struct AcpTurnMapper {
    task_id: String,
    request_id: String,
    open_message: Option<OpenMessage>,
    tool_calls: HashMap<String, ToolCallState>,
    thoughts: HashMap<String, ThoughtState>,
    todo_list_created: bool,
    /// Whether a tool call was announced in the current request stream, so the next result
    /// must be preceded by a segment boundary.
    tool_call_announced_in_segment: bool,
    /// The MCP servers the agent was given.
    mcp_servers: KnownMcpServers,
    /// What the agent reported of calls it has going outside a turn, which are not shown.
    unshown_calls: HashMap<String, ToolCallFields>,
}

impl AcpTurnMapper {
    pub(super) fn new(task_id: String, request_id: String, mcp_servers: KnownMcpServers) -> Self {
        Self {
            task_id,
            request_id,
            open_message: None,
            tool_calls: HashMap::new(),
            thoughts: HashMap::new(),
            todo_list_created: false,
            tool_call_announced_in_segment: false,
            mcp_servers,
            unshown_calls: HashMap::new(),
        }
    }

    /// Switches message stamping to the request stream opened after a [`TurnEvent::SegmentBoundary`].
    pub(super) fn start_segment(&mut self, request_id: String) {
        self.request_id = request_id;
        self.tool_call_announced_in_segment = false;
        self.open_message = None;
    }

    /// Actions that open the conversation: create the root task when it is still optimistic,
    /// then echo the user's prompt, mirroring what the MAA server streams first. A conversation
    /// ZapNG's own agent already ran in has a server-created root task: the harness joins it
    /// instead of creating another one, which would replace the existing task and lose its
    /// history.
    pub(super) fn initial_actions(&self, prompt: &str, create_task: bool) -> Vec<ClientAction> {
        let mut actions = Vec::with_capacity(2);
        if create_task {
            actions.push(action(client_action::Action::CreateTask(CreateTask {
                task: Some(Task {
                    id: self.task_id.clone(),
                    ..Default::default()
                }),
            })));
        }
        actions.push(self.user_query_action(prompt));
        actions
    }

    /// Adds a short agent-authored notice to the conversation, e.g. why the earlier session
    /// could not be reopened. It ends any open message, so the agent's next chunk starts a new
    /// one.
    pub(super) fn notice_action(&mut self, text: &str) -> ClientAction {
        self.open_message = None;
        self.add_messages(vec![self.new_message(MessageKind::AgentOutput(
            AgentOutput {
                text: text.to_owned(),
            },
        ))])
    }

    /// Echoes a user prompt into the task, as the MAA server does for each request.
    pub(super) fn user_query_action(&self, prompt: &str) -> ClientAction {
        self.add_messages(vec![self.new_message(MessageKind::UserQuery(UserQuery {
            query: prompt.to_owned(),
            ..Default::default()
        }))])
    }

    /// Echoes a user prompt that joined the turn in flight. The agent's next chunk is a reply
    /// to it, so the message open before it must not be extended past it.
    pub(super) fn steered_user_query_action(&mut self, prompt: &str) -> ClientAction {
        self.open_message = None;
        self.user_query_action(prompt)
    }

    pub(super) fn map_update(&mut self, update: SessionUpdate) -> Vec<TurnEvent> {
        match update {
            SessionUpdate::AgentMessageChunk {
                content,
                message_id,
                ..
            } => actions(self.chunk(StreamKind::Output, content.as_text(), message_id)),
            SessionUpdate::AgentThoughtChunk {
                content,
                message_id,
            } => actions(self.chunk(StreamKind::Thought, content.as_text(), message_id)),
            // The prompt was already echoed by `initial_actions`.
            SessionUpdate::UserMessageChunk { .. } => Vec::new(),
            SessionUpdate::ToolCall { call } => self.tool_call(call),
            SessionUpdate::ToolCallUpdate { call } => self.tool_call_update(call),
            SessionUpdate::Plan { entries } => actions(self.plan(&entries)),
            SessionUpdate::UsageUpdate { .. } | SessionUpdate::Unsupported => Vec::new(),
        }
    }

    /// Events that close the turn: a cancelled result for every tool call the agent never
    /// finished, so nothing is left pending in the conversation.
    pub(super) fn finish_events(&mut self) -> Vec<TurnEvent> {
        self.open_message = None;
        let mut unfinished: Vec<String> = self
            .tool_calls
            .iter()
            .filter(|(_, state)| !state.has_result)
            .map(|(id, _)| id.clone())
            .collect();
        unfinished.sort();
        if unfinished.is_empty() {
            return Vec::new();
        }
        let mut events = self.rewrite_stale(&unfinished);
        events.extend(self.boundary_before_results());
        let messages: Vec<Message> = unfinished
            .into_iter()
            .filter_map(|tool_call_id| {
                let state = self.tool_calls.get_mut(&tool_call_id)?;
                state.has_result = true;
                state.is_cancelled = true;
                let cancelled = state.cancelled_result();
                // The agent may go on with the call and ask about it later.
                self.unshown_calls
                    .insert(tool_call_id, state.reported.clone());
                Some(self.result_message(cancelled))
            })
            .collect();
        events.push(TurnEvent::Actions(vec![self.add_messages(messages)]));
        events
    }

    /// Whether a call the conversation shows has no result yet.
    pub(super) fn has_unfinished_calls(&self) -> bool {
        self.tool_calls.values().any(|state| !state.has_result)
    }

    /// Notes what the agent reports of `call` while no turn is open to show it in, so that a
    /// permission request that only names the call can be described.
    pub(super) fn note_unshown_call(&mut self, call: &ToolCallFields) {
        if matches!(
            call.status,
            Some(ToolCallStatus::Completed | ToolCallStatus::Failed)
        ) {
            self.unshown_calls.remove(&call.tool_call_id);
        } else {
            let known = self
                .unshown_calls
                .entry(call.tool_call_id.clone())
                .or_default();
            remember(known, call);
        }
    }

    pub(super) fn task_id(&self) -> &str {
        &self.task_id
    }

    /// Readies the call the agent asks permission for to be put to the user: it is announced if
    /// the agent has not done so yet, and shows what the user is asked about. The request may
    /// name the call alone, so what the agent reported of it before counts too.
    pub(super) fn ask(&mut self, call: ToolCallFields) -> AskedCall {
        let tool_call_id = call.tool_call_id.clone();
        let mut known = self
            .tool_calls
            .get(&tool_call_id)
            .filter(|state| !state.has_result)
            .map(|state| state.reported.clone())
            .or_else(|| self.unshown_calls.remove(&tool_call_id))
            .unwrap_or_default();
        remember(&mut known, &call);

        let mcp_arguments = self.mcp_servers.recognize(&known).map(|mcp| mcp.args);
        let command = shown_command(&known).filter(|_| mcp_arguments.is_none());
        let description = describe(&known, note_of(&call), mcp_arguments);

        let mut events = Vec::new();
        let announced = self
            .tool_calls
            .get(&tool_call_id)
            .filter(|state| !state.has_result)
            .map(|state| matches!(state.projection, ToolProjection::Shell { .. }));
        // A call announced as another kind of tool cannot be rewritten in place.
        let is_announced = match announced {
            Some(shows_command) if command.is_some() && !shows_command => {
                events.extend(self.cancel_call(&tool_call_id));
                false
            }
            announced => announced.is_some(),
        };
        if is_announced {
            // Changes nothing when the call already shows this. The note is no output of the
            // tool, so only diffs are passed on.
            events.extend(self.tool_call_update(ToolCallFields {
                tool_call_id: tool_call_id.clone(),
                kind: call.kind,
                raw_input: match &command {
                    Some(command) => Some(serde_json::json!({ "command": command })),
                    None => call.raw_input,
                },
                content: call.content.map(without_text),
                ..Default::default()
            }));
        } else {
            self.thoughts.remove(&tool_call_id);
            let projection = match command {
                Some(command) => ToolProjection::Shell { command },
                None => {
                    match ToolProjection::for_call(&known, &description.title, &self.mcp_servers) {
                        // The title of a tool that is no command.
                        ToolProjection::Shell { .. } => ToolProjection::Generic {
                            name: mcp_tool_name(known.kind, &description.title),
                            args: generic_args(known.raw_input.as_ref()),
                        },
                        projection => projection,
                    }
                }
            };
            let announcement = ToolCallFields {
                content: known.content.clone().map(without_text),
                status: None,
                raw_output: None,
                ..known
            };
            events.extend(self.announce(announcement, description.title.clone(), projection));
        }
        AskedCall {
            events,
            action_id: self
                .tool_calls
                .get(&tool_call_id)
                .map(|state| state.action_id.clone())
                .unwrap_or_default(),
            description,
        }
    }

    /// The events that show an unfinished call, such as one the user refused, as cancelled. What
    /// the agent reports of it afterwards is not shown.
    pub(super) fn cancel_call(&mut self, tool_call_id: &str) -> Vec<TurnEvent> {
        let Some(state) = self
            .tool_calls
            .get_mut(tool_call_id)
            .filter(|state| !state.has_result)
        else {
            return Vec::new();
        };
        state.has_result = true;
        state.is_cancelled = true;
        let cancelled = state.cancelled_result();
        let mut events = self.rewrite_stale([&tool_call_id.to_owned()]);
        events.extend(self.boundary_before_results());
        events.push(TurnEvent::Actions(vec![
            self.add_messages(vec![self.result_message(cancelled)]),
        ]));
        events
    }

    fn result_message(&self, result: ToolCallResult) -> Message {
        // ZapNG's own agent reads the result when the conversation is handed to it.
        let server_message_data = result
            .result
            .as_ref()
            .map(text_to_store)
            .unwrap_or_default();
        Message {
            server_message_data,
            ..self.new_message(MessageKind::ToolCallResult(result))
        }
    }

    /// A boundary is required when results would otherwise land in the same stream as the tool
    /// calls they answer.
    fn boundary_before_results(&mut self) -> Vec<TurnEvent> {
        if self.tool_call_announced_in_segment {
            self.tool_call_announced_in_segment = false;
            self.open_message = None;
            vec![TurnEvent::SegmentBoundary]
        } else {
            Vec::new()
        }
    }

    fn chunk(
        &mut self,
        kind: StreamKind,
        text: String,
        acp_message_id: Option<String>,
    ) -> Vec<ClientAction> {
        if text.is_empty() {
            return Vec::new();
        }
        let continues_open_message = self.open_message.as_ref().is_some_and(|open| {
            open.kind == kind && (acp_message_id.is_none() || open.acp_message_id == acp_message_id)
        });
        let payload = |text: String| match kind {
            StreamKind::Output => MessageKind::AgentOutput(AgentOutput { text }),
            StreamKind::Thought => MessageKind::AgentReasoning(AgentReasoning {
                reasoning: text,
                finished_duration: None,
            }),
        };
        if continues_open_message {
            let message_id = self
                .open_message
                .as_ref()
                .map(|open| open.message_id.clone())
                .unwrap_or_default();
            let path = match kind {
                StreamKind::Output => AGENT_OUTPUT_TEXT_PATH,
                StreamKind::Thought => AGENT_REASONING_TEXT_PATH,
            };
            return vec![action(client_action::Action::AppendToMessageContent(
                AppendToMessageContent {
                    task_id: self.task_id.clone(),
                    message: Some(Message {
                        id: message_id,
                        task_id: self.task_id.clone(),
                        request_id: self.request_id.clone(),
                        message: Some(payload(text)),
                        ..Default::default()
                    }),
                    mask: Some(FieldMask {
                        paths: vec![path.to_owned()],
                    }),
                },
            ))];
        }
        let message = self.new_message(payload(text));
        self.open_message = Some(OpenMessage {
            kind,
            acp_message_id,
            message_id: message.id.clone(),
        });
        vec![self.add_messages(vec![message])]
    }

    fn tool_call(&mut self, call: ToolCallFields) -> Vec<TurnEvent> {
        // A finished call's id may be reused by the agent in a later turn; only an unfinished
        // one is the same call.
        if self
            .tool_calls
            .get(&call.tool_call_id)
            .is_some_and(|state| !state.has_result)
            || self
                .thoughts
                .get(&call.tool_call_id)
                .is_some_and(|thought| !thought.finished)
        {
            return self.tool_call_update(call);
        }
        if call.kind == Some(ToolKind::Think) {
            return self.thought_call(call);
        }
        let title = call.title.clone().unwrap_or_else(|| "Tool call".to_owned());
        let projection = ToolProjection::for_call(&call, &title, &self.mcp_servers);
        self.announce(call, title, projection)
    }

    fn announce(
        &mut self,
        call: ToolCallFields,
        title: String,
        projection: ToolProjection,
    ) -> Vec<TurnEvent> {
        self.open_message = None;
        let action_id = new_external_action_id();
        let message = self.new_message(MessageKind::ToolCall(ToolCall {
            tool_call_id: action_id.clone(),
            tool: Some(projection.tool(&title)),
        }));
        let output = projection.output_text(call.content.as_deref(), call.raw_output.as_ref());
        let mut state = ToolCallState {
            action_id,
            message_id: message.id.clone(),
            request_id: self.request_id.clone(),
            kind: call.kind,
            title,
            projection,
            output,
            raw_output: call.raw_output.clone(),
            reported: ToolCallFields::default(),
            has_result: false,
            is_cancelled: false,
            is_stale: false,
        };
        remember(&mut state.reported, &call);
        self.tool_calls.insert(call.tool_call_id.clone(), state);
        self.tool_call_announced_in_segment = true;

        let mut events = vec![TurnEvent::Actions(vec![self.add_messages(vec![message])])];
        if let Some(result) = self.result_if_finished(&call.tool_call_id, call.status) {
            events.extend(self.boundary_before_results());
            events.push(TurnEvent::Actions(vec![self.add_messages(vec![result])]));
        }
        events
    }

    fn tool_call_update(&mut self, call: ToolCallFields) -> Vec<TurnEvent> {
        if self.thoughts.contains_key(&call.tool_call_id) {
            return self.thought_call(call);
        }
        if !self.tool_calls.contains_key(&call.tool_call_id) {
            return self.tool_call(call);
        }
        if let Some(events) = self.reproject_as_file_edits(&call) {
            return events;
        }
        self.open_message = None;
        let Some(state) = self.tool_calls.get_mut(&call.tool_call_id) else {
            return Vec::new();
        };
        remember(&mut state.reported, &call);
        if let Some(title) = call.title.clone() {
            state.title = title;
        }
        if call.kind.is_some() {
            state.kind = call.kind;
        }
        // Agents may announce a call before its input has streamed in, so input that arrives
        // later is written back onto the announced call.
        let mut input_changed = false;
        match &mut state.projection {
            // The server and tool were fixed when the call was announced; only the arguments
            // follow a later input. An update may carry the input alone, so the announced title
            // stands in for the label that named the call.
            ToolProjection::Mcp { args, .. } => {
                if call.raw_input.is_some() {
                    let mut refined = call.clone();
                    if refined.name.is_none() && refined.title.is_none() {
                        refined.title = Some(state.title.clone());
                    }
                    if let Some(mcp) = self.mcp_servers.recognize(&refined) {
                        let updated = generic_args(mcp.args.as_ref());
                        if *args != updated {
                            *args = updated;
                            input_changed = true;
                        }
                    }
                }
            }
            ToolProjection::Shell { command } => {
                if call.raw_input.is_some()
                    && let Some(updated) =
                        command_from_raw_input(call.raw_input.as_ref(), state.kind, "")
                    && *command != updated
                {
                    *command = updated;
                    input_changed = true;
                }
            }
            // Claude Code sends the diff of the applied change once the edit is done, which
            // says better than the announced one what happened.
            ToolProjection::FileEdits { changes } => {
                if let [FileChange::Create { path, .. }] = changes.as_slice()
                    && is_overwrite_note(call.content.as_deref(), path)
                {
                    state.reported.content = None;
                    state.reported.locations = Some(vec![ToolCallLocation { path: path.clone() }]);
                }
                let updated = file_changes(&state.reported);
                if !state.is_cancelled && *changes != updated {
                    // The text of a new file streams in over many updates. The conversation
                    // shows no edit before its end, so until then only the names count.
                    let is_named_anew = !changes
                        .iter()
                        .map(FileChange::path)
                        .eq(updated.iter().map(FileChange::path));
                    *changes = updated;
                    state.is_stale = true;
                    input_changed = is_named_anew;
                }
                input_changed |= state.is_stale
                    && (state.has_result
                        || matches!(
                            call.status,
                            Some(ToolCallStatus::Completed | ToolCallStatus::Failed)
                        ));
            }
            ToolProjection::Generic { args, .. } => {
                if call.raw_input.is_some() {
                    let updated = generic_args(call.raw_input.as_ref());
                    if *args != updated {
                        *args = updated;
                        input_changed = true;
                    }
                }
            }
            ToolProjection::ReadFiles { .. } => {}
        }
        let output = state
            .projection
            .output_text(call.content.as_deref(), call.raw_output.as_ref());
        if !output.is_empty() {
            state.output = output;
        }
        if call.raw_output.is_some() {
            state.raw_output = call.raw_output.clone();
        }
        let mut events = Vec::new();
        if input_changed {
            events.extend(self.rewrite_call(&call.tool_call_id));
        }
        if let Some(result) = self.result_if_finished(&call.tool_call_id, call.status) {
            events.extend(self.boundary_before_results());
            events.push(TurnEvent::Actions(vec![self.add_messages(vec![result])]));
        }
        events
    }

    /// Writes what is known of an announced call back onto its message.
    fn rewrite_call(&mut self, tool_call_id: &str) -> Option<TurnEvent> {
        let state = self.tool_calls.get_mut(tool_call_id)?;
        state.is_stale = false;
        let message = Message {
            id: state.message_id.clone(),
            task_id: self.task_id.clone(),
            request_id: state.request_id.clone(),
            message: Some(MessageKind::ToolCall(ToolCall {
                tool_call_id: state.action_id.clone(),
                tool: Some(state.projection.tool(&state.title)),
            })),
            ..Default::default()
        };
        let is_edit = matches!(state.projection, ToolProjection::FileEdits { .. });
        if is_edit && state.request_id != self.request_id {
            return Some(TurnEvent::AmendToolCall(Box::new(message)));
        }
        Some(TurnEvent::Actions(vec![action(
            client_action::Action::UpdateTaskMessage(UpdateTaskMessage {
                task_id: self.task_id.clone(),
                message: Some(message),
                mask: Some(FieldMask {
                    paths: vec![TOOL_CALL_PATH.to_owned()],
                }),
            }),
        )]))
    }

    /// The events that bring the messages of those of `calls` up to date that are not.
    fn rewrite_stale<'a>(&mut self, calls: impl IntoIterator<Item = &'a String>) -> Vec<TurnEvent> {
        calls
            .into_iter()
            .filter_map(|id| {
                self.tool_calls.get(id).filter(|state| state.is_stale)?;
                self.rewrite_call(id)
            })
            .collect()
    }

    /// Some agents say only on a later update that the call edits files. The announced generic
    /// call cannot be rewritten in place, so it is cancelled and the edit is re-announced as a
    /// file edit under a fresh action id.
    fn reproject_as_file_edits(&mut self, call: &ToolCallFields) -> Option<Vec<TurnEvent>> {
        let state = self.tool_calls.get(&call.tool_call_id)?;
        let kind = call.kind.or(state.kind);
        if state.has_result
            || kind != Some(ToolKind::Edit)
            || !matches!(state.projection, ToolProjection::Generic { .. })
        {
            return None;
        }
        let previous = self.tool_calls.remove(&call.tool_call_id)?;
        let mut events = self.boundary_before_results();
        events.push(TurnEvent::Actions(vec![self.add_messages(vec![
            self.result_message(previous.cancelled_result()),
        ])]));
        let mut merged = previous.reported;
        remember(&mut merged, call);
        merged.title = merged.title.or(Some(previous.title));
        merged.kind = kind;
        merged.status = call.status;
        merged.content = call.content.clone();
        merged.raw_output = call.raw_output.clone();
        events.extend(self.tool_call(merged));
        Some(events)
    }

    /// Streams a `think` tool call as reasoning. The thought's text may arrive on the
    /// announcement, on updates, or both.
    fn thought_call(&mut self, call: ToolCallFields) -> Vec<TurnEvent> {
        let text = thought_text(&call);
        let finished = matches!(
            call.status,
            Some(ToolCallStatus::Completed | ToolCallStatus::Failed)
        );
        let new_text = {
            let thought = self
                .thoughts
                .entry(call.tool_call_id.clone())
                .or_insert_with(|| ThoughtState {
                    emitted: String::new(),
                    finished: false,
                });
            let new_text = match text.strip_prefix(thought.emitted.as_str()) {
                Some(suffix) => suffix.to_owned(),
                None => text,
            };
            thought.emitted.push_str(&new_text);
            thought.finished |= finished;
            new_text
        };
        let acp_message_id = Some(format!("think:{}", call.tool_call_id));
        let events = actions(self.chunk(StreamKind::Thought, new_text, acp_message_id));
        if finished {
            self.open_message = None;
        }
        events
    }

    fn result_if_finished(
        &mut self,
        tool_call_id: &str,
        status: Option<ToolCallStatus>,
    ) -> Option<Message> {
        let failed = match status {
            Some(ToolCallStatus::Completed) => false,
            Some(ToolCallStatus::Failed) => true,
            Some(
                ToolCallStatus::Pending | ToolCallStatus::InProgress | ToolCallStatus::Unknown,
            )
            | None => return None,
        };
        let state = self.tool_calls.get_mut(tool_call_id)?;
        if state.has_result {
            return None;
        }
        state.has_result = true;
        let action_id = state.action_id.clone();
        let is_edit = matches!(state.projection, ToolProjection::FileEdits { .. });
        let output = if state.output.is_empty() && failed && !is_edit {
            format!("{} failed", state.title)
        } else {
            state.output.clone()
        };
        let result = state
            .projection
            .result(&action_id, output, state.raw_output.as_ref(), failed);
        Some(self.result_message(ToolCallResult {
            tool_call_id: action_id,
            context: None,
            result: Some(result),
        }))
    }

    fn plan(&mut self, entries: &[PlanEntry]) -> Vec<ClientAction> {
        self.open_message = None;
        let todo_id = |index: usize| format!("acp-todo-{index}");
        let operation = if self.todo_list_created {
            let completed: Vec<String> = entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.status.as_deref() == Some("completed"))
                .map(|(index, _)| todo_id(index))
                .collect();
            if completed.is_empty() {
                return Vec::new();
            }
            TodoOperation::MarkTodosCompleted(MarkTodosCompleted {
                todo_ids: completed,
            })
        } else {
            self.todo_list_created = true;
            TodoOperation::CreateTodoList(CreateTodoList {
                initial_todos: entries
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| TodoItem {
                        id: todo_id(index),
                        title: entry.content.clone(),
                        description: entry.priority.clone().unwrap_or_default(),
                    })
                    .collect(),
            })
        };
        vec![
            self.add_messages(vec![self.new_message(MessageKind::UpdateTodos(
                UpdateTodos {
                    operation: Some(operation),
                },
            ))]),
        ]
    }

    fn add_messages(&self, messages: Vec<Message>) -> ClientAction {
        action(client_action::Action::AddMessagesToTask(
            AddMessagesToTask {
                task_id: self.task_id.clone(),
                messages,
            },
        ))
    }

    fn new_message(&self, kind: MessageKind) -> Message {
        Message {
            id: Uuid::new_v4().to_string(),
            task_id: self.task_id.clone(),
            request_id: self.request_id.clone(),
            timestamp: Some(prost_types::Timestamp::from(SystemTime::now())),
            message: Some(kind),
            ..Default::default()
        }
    }
}

fn action(action: client_action::Action) -> ClientAction {
    ClientAction {
        action: Some(action),
    }
}

fn actions(actions: Vec<ClientAction>) -> Vec<TurnEvent> {
    if actions.is_empty() {
        Vec::new()
    } else {
        vec![TurnEvent::Actions(actions)]
    }
}

/// Extracts the shell command an `execute` tool call runs, trying the common `rawInput` shapes
/// before falling back to the title.
pub(super) fn command_from_raw_input(
    raw_input: Option<&Value>,
    kind: Option<ToolKind>,
    title: &str,
) -> Option<String> {
    if kind != Some(ToolKind::Execute) {
        return None;
    }
    command_in_input(raw_input).or_else(|| (!title.is_empty()).then(|| title.to_owned()))
}

/// The keys under which agents' shell tools take their command.
pub(super) const COMMAND_KEYS: &[&str] = &["command", "cmd", "commandLine"];

/// The command a tool's input names.
pub(super) fn command_in_input(raw_input: Option<&Value>) -> Option<String> {
    let input = raw_input?;
    let value = COMMAND_KEYS.iter().find_map(|key| input.get(key))?;
    let command = match value {
        Value::String(command) => command.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        _ => return None,
    };
    (!command.is_empty()).then_some(command)
}

/// Adds what `update` reports of a call to what is `known` of it. Of its content only diffs are
/// kept: they say what the call changes, where text is mostly its output.
fn remember(known: &mut ToolCallFields, update: &ToolCallFields) {
    fn take<T: Clone>(known: &mut Option<T>, update: &Option<T>) {
        if update.is_some() {
            known.clone_from(update);
        }
    }
    known.tool_call_id.clone_from(&update.tool_call_id);
    take(&mut known.name, &update.name);
    take(&mut known.title, &update.title);
    take(&mut known.kind, &update.kind);
    take(&mut known.locations, &update.locations);
    take(&mut known.raw_input, &update.raw_input);
    take(&mut known.meta, &update.meta);
    let changes = update.content.clone().map(without_text).unwrap_or_default();
    if !changes.is_empty() {
        known.content = Some(changes);
    }
}

fn without_text(mut content: Vec<ToolCallContent>) -> Vec<ToolCallContent> {
    content.retain(|item| matches!(item, ToolCallContent::Diff { .. }));
    content
}

/// Codex reports every command wrapped in the shell it runs it with (`/bin/zsh -lc 'git push'`).
/// Rewrites its call to carry the command the agent wrote, which is what the command lists are
/// about and what the user reads. A shell the agent itself calls is inside the wrapper and stays.
pub(super) fn unwrap_codex_shell(call: &mut ToolCallFields) {
    let Some(command) = call
        .raw_input
        .as_mut()
        .and_then(|input| input.get_mut("command"))
    else {
        return;
    };
    let words = match &*command {
        Value::String(line) => shlex::split(line),
        Value::Array(words) => words
            .iter()
            .map(|word| word.as_str().map(str::to_owned))
            .collect(),
        _ => None,
    };
    let Some([shell, flag, script]) = words.and_then(|words| <[String; 3]>::try_from(words).ok())
    else {
        return;
    };
    let shell = shell.rsplit('/').next().unwrap_or_default();
    if matches!(shell, "bash" | "zsh" | "sh") && matches!(flag.as_str(), "-lc" | "-c") {
        *command = Value::String(script);
    }
}

/// The file a `read`, `edit`, `delete`, or `move` tool call targets, under the key each agent's
/// file tools use.
pub(super) fn path_from_raw_input(raw_input: Option<&Value>) -> Option<String> {
    ["file_path", "path", "absolute_path", "filePath"]
        .iter()
        .find_map(|key| raw_input?.get(key)?.as_str())
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
}

/// Read tools express a window as a 1-based start line (`offset` / `line`) and a `limit`; both
/// are needed for a closed range.
fn line_range_from_raw_input(raw_input: Option<&Value>) -> Option<FileContentLineRange> {
    let input = raw_input?;
    let start = ["offset", "line"]
        .iter()
        .find_map(|key| input.get(key)?.as_u64())?;
    let limit = input.get("limit")?.as_u64()?;
    let start = u32::try_from(start.max(1)).ok()?;
    let end = u32::try_from(u64::from(start).checked_add(limit.saturating_sub(1))?).ok()?;
    Some(FileContentLineRange { start, end })
}

/// Every diff among a call's content.
pub(super) fn diffs(content: Option<&[ToolCallContent]>) -> Vec<FileDiffTexts> {
    content
        .unwrap_or_default()
        .iter()
        .filter_map(diff)
        .collect()
}

/// A diff's path, its old text (`None` for a new file) and its new text.
type FileDiffTexts = (String, Option<String>, String);

fn diff(item: &ToolCallContent) -> Option<FileDiffTexts> {
    match item {
        ToolCallContent::Diff {
            path,
            old_text,
            new_text,
            ..
        } => Some((path.clone(), old_text.clone(), new_text.clone())),
        ToolCallContent::Content { .. }
        | ToolCallContent::Terminal { .. }
        | ToolCallContent::Unsupported => None,
    }
}

/// The text of a `think` call: its content blocks, else the thought carried in its input, else
/// its title.
fn thought_text(call: &ToolCallFields) -> String {
    let from_content = tool_output_text(call.content.as_deref(), None);
    if !from_content.is_empty() {
        return from_content;
    }
    let from_input = call.raw_input.as_ref().and_then(|input| {
        ["thought", "thinking", "text", "content"]
            .iter()
            .find_map(|key| input.get(key)?.as_str())
            .map(str::to_owned)
    });
    from_input
        .filter(|text| !text.is_empty())
        .or_else(|| call.title.clone())
        .unwrap_or_default()
}

/// The arguments shown for a generic tool call. The conversation rejects a `CallMcpTool` without
/// args, so an absent or non-object `rawInput` still yields a struct: a non-object input is
/// carried under `input`, and no input is an empty struct.
fn generic_args(raw_input: Option<&Value>) -> prost_types::Struct {
    let Some(input) = raw_input else {
        return prost_types::Struct::default();
    };
    let input = match input {
        Value::Object(_) => input.clone(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            serde_json::json!({ "input": input })
        }
    };
    match serde_json_to_prost(input).ok().and_then(|value| value.kind) {
        Some(prost_types::value::Kind::StructValue(fields)) => fields,
        _ => prost_types::Struct::default(),
    }
}

fn mcp_tool_name(kind: Option<ToolKind>, title: &str) -> String {
    let kind = match kind {
        Some(ToolKind::Read) => "read",
        Some(ToolKind::Edit) => "edit",
        Some(ToolKind::Delete) => "delete",
        Some(ToolKind::Move) => "move",
        Some(ToolKind::Search) => "search",
        Some(ToolKind::Execute) => "execute",
        Some(ToolKind::Think) => "think",
        Some(ToolKind::Fetch) => "fetch",
        Some(ToolKind::SwitchMode) => "switch_mode",
        Some(ToolKind::Other | ToolKind::Unknown) | None => "tool",
    };
    if title.is_empty() {
        kind.to_owned()
    } else {
        format!("{kind}: {title}")
    }
}

fn tool_output_text(content: Option<&[ToolCallContent]>, raw_output: Option<&Value>) -> String {
    let mut parts: Vec<String> = content
        .unwrap_or_default()
        .iter()
        .filter_map(|item| match item {
            ToolCallContent::Content { content } => {
                let text = content.as_text();
                (!text.is_empty()).then_some(text)
            }
            ToolCallContent::Diff {
                path,
                old_text,
                new_text,
                ..
            } => Some(render_diff(path, old_text.as_deref(), new_text)),
            ToolCallContent::Terminal { terminal_id } => Some(format!("[terminal {terminal_id}]")),
            ToolCallContent::Unsupported => None,
        })
        .collect();
    if parts.is_empty()
        && let Some(raw_output) = raw_output
    {
        parts.push(match raw_output {
            Value::String(text) => text.clone(),
            other => serde_json::to_string_pretty(other).unwrap_or_default(),
        });
    }
    parts.join("\n")
}

fn render_diff(path: &str, old_text: Option<&str>, new_text: &str) -> String {
    let mut rendered = format!("--- {path}\n+++ {path}\n");
    if let Some(old_text) = old_text {
        for line in old_text.lines() {
            rendered.push('-');
            rendered.push_str(line);
            rendered.push('\n');
        }
    }
    for line in new_text.lines() {
        rendered.push('+');
        rendered.push_str(line);
        rendered.push('\n');
    }
    rendered
}

#[cfg(test)]
#[path = "mapping_tests.rs"]
mod tests;
