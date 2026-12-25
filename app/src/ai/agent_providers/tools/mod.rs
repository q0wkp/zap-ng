// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: added notes for edits that matched only loosely and recognition of tool calls with invalid arguments.

//! BYOP 模式下 OpenAI tool calling 的双向翻译注册表。
//!
//! 每个 warp 内置 tool(`api::message::tool_call::Tool` 的 variant)对应一个
//! [`OpenAiTool`] 描述: function name + JSON Schema + 反向解析 args + 把执行
//! result 序列化为给上游模型看的字符串。
//!
//! ## 当前实现的子集(Phase 3a 第一批)
//!
//! - `run_shell_command`
//! - `read_files`
//!
//! 后续轮次扩展:`grep` / `file_glob_v2` / `apply_file_diffs` / `call_mcp_tool` 等。
//!
//! ## 闭环说明
//!
//! 模型回 `tool_calls` → `from_args` 翻成 `tool_call::Tool` → 我们 emit
//! `Message::ToolCall { tool_call_id, tool }` → warp 自家 `convert_from.rs`
//! 自动翻成 `AIAgentAction` → executor 走 profile 权限/弹窗 → 执行 → result
//! 自动写回 conversation → 触发下一轮 byop request → 我们的 `result_to_json`
//! 把 result 序列化为 `role=tool, tool_call_id=...` 的 content 给上游。

pub mod ask;
pub mod coerce;
pub mod declined;
pub mod documents;
pub mod edit;
pub mod exa;
pub mod files;
pub mod host_memory;
pub mod long_shell;
pub mod markers;
pub mod mcp;
pub mod search;
pub mod shell;
pub mod skill;
pub mod suggest;
pub mod todowrite;
pub mod web_runtime;
pub mod webfetch;
pub mod websearch;

use anyhow::Result;
use serde_json::{Value, json};
use warp_multi_agent_api as api;

use super::chat_stream::TRUNCATED_OUTPUT_ERROR;
use crate::ai::agent::AIAgentActionResult;
use crate::ai::blocklist::SSH_SESSION_ESTABLISHED_NOTE;

/// 一条 tool 的双向适配描述。
///
/// **命名历史**:最早 BYOP 只接 OpenAI 兼容协议,后改用 genai SDK 跨 5 种 adapter
/// (OpenAI / OpenAIResp / Gemini / Anthropic / Ollama)。结构体名沿用 `OpenAiTool`
/// 保留 git blame,但所承载的 JSON Schema 是 OpenAPI 标准,各 adapter 由 genai 内部
/// 自动重写为各自原生格式(如 Anthropic input_schema、Gemini function_declarations)。
pub struct OpenAiTool {
    /// 给上游 LLM 的 function name(模型在响应中按此名调用)。
    pub name: &'static str,
    /// 给 LLM 的描述。
    pub description: &'static str,
    /// 参数 JSON Schema(OpenAPI 标准)。返回闭包以避免在 const 中构造 serde_json::Value。
    pub parameters: fn() -> Value,
    /// 反向解析: 上游模型返回的 args JSON 字符串 → warp 内部 `tool_call::Tool` variant。
    pub from_args: fn(args: &str) -> Result<api::message::tool_call::Tool>,
    /// 把 ToolCallResult 中对应该 tool 的 `Result` variant 转成给上游模型可读的 JSON。
    /// 没有匹配的 variant 时返回 `None`(让调用方 fallback 到 generic 序列化)。
    pub result_to_json: fn(&api::message::tool_call_result::Result) -> Option<Value>,
}

/// The `status` a finished shell command is given. The block of an `ssh` command is finished by the
/// remote shell that takes over the terminal, while `ssh` itself keeps running: such a result is
/// not called `completed`, which a model reads as `ssh` having exited.
pub(crate) fn finished_command_status(output: &str) -> &'static str {
    if output.contains(SSH_SESSION_ESTABLISHED_NOTE) {
        "ssh_session_established"
    } else {
        "completed"
    }
}

/// Serializes process-tree liveness evidence attached to a long-running
/// command snapshot, so BYOP models see the same signal Warp's server does.
pub(crate) fn long_running_activity_to_json(
    activity: Option<&api::LongRunningShellCommandActivity>,
) -> Value {
    use api::long_running_shell_command_activity::process_activity::State;

    let Some(activity) = activity else {
        return Value::Null;
    };
    let since_last_activity_ms = activity.since_last_activity.as_ref().and_then(|duration| {
        u64::try_from(duration.seconds)
            .ok()
            .and_then(|seconds| seconds.checked_mul(1000))
            .map(|ms| ms + u64::from(duration.nanos.unsigned_abs()) / 1_000_000)
    });
    let process = activity.process.as_ref().map(|process| {
        let state = match State::try_from(process.state) {
            Ok(State::Unknown) => "unknown",
            Ok(State::Running) => "running",
            Ok(State::Sleeping) => "sleeping",
            Ok(State::DiskWait) => "disk_wait",
            Ok(State::Stopped) => "stopped",
            Ok(State::Zombie) => "zombie",
            Ok(State::Unspecified) | Err(_) => "unspecified",
        };
        json!({
            "state": state,
            "cpu_time_delta_ms": process.cpu_time_delta_ms,
            "live_process_count": process.live_process_count,
            "io_write_bytes_delta": process.io_write_bytes_delta,
        })
    });
    json!({
        "since_last_activity_ms": since_last_activity_ms,
        "process": process,
    })
}

impl OpenAiTool {
    /// 转 genai `Tool`(用于喂给 `ChatRequest.tools`)。
    pub fn to_genai_tool(&self) -> genai::chat::Tool {
        genai::chat::Tool::new(self.name)
            .with_description(self.description)
            .with_schema((self.parameters)())
    }
}

/// 注册表:全部已支持的 BYOP tool。
pub const REGISTRY: &[&OpenAiTool] = &[
    &shell::RUN_SHELL_COMMAND,
    &files::READ_FILES,
    &search::GREP,
    &search::FILE_GLOB_V2,
    &edit::APPLY_FILE_DIFFS,
    &long_shell::WRITE_TO_LONG_RUNNING_SHELL_COMMAND,
    &long_shell::READ_SHELL_COMMAND_OUTPUT,
    &ask::ASK_USER_QUESTION,
    &skill::READ_SKILL,
    // 本地文档系统(AIDocumentModel)
    &documents::READ_DOCUMENTS,
    &documents::EDIT_DOCUMENTS,
    &documents::CREATE_DOCUMENTS,
    // 用户建议类(本地 channel + UI)
    &suggest::SUGGEST_NEW_CONVERSATION,
    &suggest::SUGGEST_PROMPT,
    // UI marker(无副作用,信号通知前端)
    &markers::OPEN_CODE_REVIEW,
    &markers::TRANSFER_SHELL_CONTROL,
    // 本地 todo list(BYOP 自合成 Message::UpdateTodos,不走 protobuf executor)
    &todowrite::TODOWRITE,
    // The memory of the SSH host, written only when the user asks; answered by chat_stream.
    &host_memory::REMEMBER_FOR_SSH_HOST,
    // BYOP-only 网络工具:不映射到 protobuf executor variant,由 chat_stream
    // 在 parse_incoming_tool_call 之前按 name 拦截,直接调 web_runtime 跑 HTTP。
    // gating:profile.web_search_enabled=false 时,build_tools_array 会过滤掉。
    &webfetch::WEBFETCH,
    &websearch::WEBSEARCH,
];

/// 按 OpenAI function name 反查注册表。
pub fn lookup(name: &str) -> Option<&'static OpenAiTool> {
    REGISTRY.iter().copied().find(|t| t.name == name)
}

/// 给定一条 ToolCallResult,优先在 REGISTRY 中找到对应的 tool 并用其 `result_to_json`
/// 序列化;找不到时尝试 MCP 通用序列化;再兜底到一个简短描述,避免 panic。
pub fn serialize_result(result: &api::message::ToolCallResult) -> String {
    let inner = match &result.result {
        Some(r) => r,
        None => return r#"{"status":"cancelled"}"#.to_owned(),
    };
    for t in REGISTRY {
        if let Some(json) = (t.result_to_json)(inner) {
            return serde_json::to_string(&json).unwrap_or_else(|_| "{}".to_owned());
        }
    }
    if let Some(json) = mcp::serialize_result_without_text(inner) {
        return serde_json::to_string(&json).unwrap_or_else(|_| "{}".to_owned());
    }
    // Fallback:不识别的 variant(用户后续轮次还没注册的 tool 也走这里)。
    r#"{"status":"unsupported_tool_result"}"#.to_owned()
}

/// The text of a stored tool result as the model gets it in every request: the text its message
/// holds, or for a result stored only in its structured form, what [`serialize_result`] makes of
/// it.
pub fn stored_result_text(message: &api::Message, result: &api::message::ToolCallResult) -> String {
    use api::message::tool_call_result::Result as MsgR;

    let text = &message.server_message_data;
    let is_structured = match &result.result {
        // An MCP result stored with its text goes out as that text (`text_to_store`).
        Some(MsgR::CallMcpTool(_) | MsgR::ReadMcpResource(_)) => text.is_empty(),
        Some(_) => true,
        None => false,
    };
    if is_structured {
        serialize_result(result)
    } else if text.is_empty() {
        r#"{"status":"empty"}"#.to_owned()
    } else {
        text.clone()
    }
}

/// The text to store in the message of a result kept in its structured form: that of an MCP
/// result, and nothing for any other tool. A stored MCP result without it was written before the
/// text was kept, and is replayed the way it was sent then.
pub fn text_to_store(result: &api::message::tool_call_result::Result) -> String {
    mcp::serialize_result(result)
        .map(|json| json.to_string())
        .unwrap_or_default()
}

/// 把 *当前轮 client 端执行* 完毕的 `AIAgentActionResult` 序列化为 JSON 字符串
/// 喂给上游模型(role=tool 的 content)。
///
/// ## 为什么不直接用 `AIAgentActionResultType::Display`
///
/// `Display` impl 把结构化结果(尤其是 `LongRunningCommandSnapshot`)渲染成
/// `"Command 'bun repl' is long-running"` 这类一行字符串,**完全丢弃 block_id
/// (=command_id)、grid_contents、is_alt_screen_active 等关键字段**,导致下一轮
/// 模型拿不到 command_id 没法继续 read/write_to_long_running_*,长运行命令完全废掉。
///
/// ## 工作原理
///
/// 1. 复用 `app/src/ai/agent/api/convert_to.rs` 中既有的 `TryFrom<AIAgentActionResult>
///    for api::request::input::user_inputs::user_input::Input`(覆盖全部 25+ ActionResult
///    variant),拿到 `Input::ToolCallResult { result, .. }`
/// 2. inner `*Result` 类型(如 `RunShellCommandResult`)与 `api::message::tool_call_result::Result`
///    共用同一个 protobuf message,只是外层 enum 的命名空间不同,所以可以重新包一次
///    外层 enum 复用 `tools::REGISTRY` 中既有的 per-tool `result_to_json`
///    (见 `shell.rs::result_to_json` 把 `LongRunningCommandSnapshot` 拍成完整 JSON
///    包含 command_id/output/is_alt_screen_active)
/// 3. 不识别的 variant 返回 `None`,调用方 fallback 到 Display
///
/// ## 维护注意
///
/// 新增 BYOP tool 时,**这里的 enum match 必须同步加 variant**,否则该 tool 的
/// 当前轮 ActionResult 会 fallback 到 Display,丢失结构化字段。
pub fn serialize_action_result(action: &AIAgentActionResult) -> Option<String> {
    let msg_side = action_result_to_msg_result(action)?;
    for t in REGISTRY {
        if let Some(mut json) = (t.result_to_json)(&msg_side) {
            edit::add_match_notes(&mut json, action);
            return Some(serde_json::to_string(&json).unwrap_or_else(|_| "{}".to_owned()));
        }
    }
    if let Some(json) = mcp::serialize_result(&msg_side) {
        return Some(serde_json::to_string(&json).unwrap_or_else(|_| "{}".to_owned()));
    }
    None
}

/// 把当前轮 client 端执行完的 `AIAgentActionResult` 转为
/// `api::message::tool_call_result::Result` enum,供 BYOP 持久化为 task.message。
///
/// 共用 `serialize_action_result` 的 ReqR → MsgR 映射;调用方拿到后包成
/// `Message::ToolCallResult { result: Some(...), context: None, tool_call_id }`。
pub fn action_result_to_msg_result(
    action: &AIAgentActionResult,
) -> Option<api::message::tool_call_result::Result> {
    use api::message::tool_call_result::Result as MsgR;
    use api::request::input::tool_call_result::Result as ReqR;
    use api::request::input::user_inputs::user_input::Input;

    let input: Input = action.clone().try_into().ok()?;
    let req_input: ReqR = match input {
        Input::ToolCallResult(tcr) => tcr.result?,
        _ => return None,
    };
    let msg_side = match req_input {
        ReqR::RunShellCommand(r) => MsgR::RunShellCommand(r),
        ReqR::WriteToLongRunningShellCommand(r) => MsgR::WriteToLongRunningShellCommand(r),
        ReqR::ReadShellCommandOutput(r) => MsgR::ReadShellCommandOutput(r),
        ReqR::ReadFiles(r) => MsgR::ReadFiles(r),
        ReqR::Grep(r) => MsgR::Grep(r),
        ReqR::FileGlobV2(r) => MsgR::FileGlobV2(r),
        ReqR::ApplyFileDiffs(r) => MsgR::ApplyFileDiffs(r),
        ReqR::CallMcpTool(r) => MsgR::CallMcpTool(r),
        ReqR::ReadMcpResource(r) => MsgR::ReadMcpResource(r),
        ReqR::AskUserQuestion(r) => MsgR::AskUserQuestion(r),
        ReqR::ReadSkill(r) => MsgR::ReadSkill(r),
        ReqR::ReadDocuments(r) => MsgR::ReadDocuments(r),
        ReqR::EditDocuments(r) => MsgR::EditDocuments(r),
        ReqR::CreateDocuments(r) => MsgR::CreateDocuments(r),
        ReqR::SuggestNewConversation(r) => MsgR::SuggestNewConversation(r),
        ReqR::SuggestPrompt(r) => MsgR::SuggestPrompt(r),
        ReqR::OpenCodeReview(r) => MsgR::OpenCodeReview(r),
        ReqR::TransferShellCommandControlToUser(r) => MsgR::TransferShellCommandControlToUser(r),
        _ => return None,
    };
    Some(msg_side)
}

/// A tool call the model made whose arguments could not be parsed, so it was never run.
///
/// `chat_stream` answers such a call with a result that carries no `tool_call_result::Result`,
/// only an `invalid_arguments` JSON payload in the message's `server_message_data`, and asks the
/// model to retry. A call whose arguments were cut off with the generation gets a
/// `truncated_output` payload of the same shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidToolCall {
    /// The function name the model called, when the payload names it.
    pub tool_name: Option<String>,
    /// Why the arguments were rejected, when the payload says.
    pub detail: Option<String>,
}

/// Recognizes the `invalid_arguments` or `truncated_output` payload of a tool call result's
/// `server_message_data`.
pub fn parse_invalid_tool_call(server_message_data: &str) -> Option<InvalidToolCall> {
    let payload: Value = serde_json::from_str(server_message_data).ok()?;
    if !matches!(
        payload.get("error").and_then(Value::as_str),
        Some("invalid_arguments" | TRUNCATED_OUTPUT_ERROR)
    ) {
        return None;
    }
    let non_empty_string = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    Some(InvalidToolCall {
        tool_name: non_empty_string("tool"),
        detail: non_empty_string("detail"),
    })
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
