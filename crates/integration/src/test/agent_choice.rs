// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: tests for choosing and switching the agent.

//! End-to-end tests of choosing the agent, as the user does it in the real window.
//!
//! No model and no agent CLI is real in the scripted scenarios. ZapNG's own agent talks to an
//! OpenAI-compatible server inside the test process, and Claude Code and Codex are the scripted
//! ACP adapter from `app/src/ai/agent_sdk/driver/harness/acp/testdata/fake_agent.mjs`, reached
//! through wrapper scripts on the test's `PATH`. Both stand-ins record exactly what ZapNG sent
//! them. The two `test_agent_choice_real_*` tests are opt-in exceptions: they run the real
//! adapters, the real installed CLIs, and their real logins.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use mockito::Matcher;
use serde_json::{Value, json};
use settings::Setting;
use warp::integration_testing::agent_mode::enter_agent_view;
use warp::integration_testing::harness::{
    self, TestHarness, conversation_text, exchange_count, last_exchange_text, state,
};
use warp::integration_testing::settings::{
    assert_settings_section, assert_settings_widget_rendered, open_settings_page,
    type_settings_search,
};
use warp::integration_testing::view_getters::{settings_view, single_terminal_view_for_tab};
use warp::settings::{
    AISettings, AgentHarnessDefault, AgentProvider, AgentProviderApiType, AgentProviderKind,
    AgentProviderModel, PromptSubmissionMode,
};
use warp::settings_view::{AISettingsPageAction, SettingsSection, agent_harness_default_widget_id};
use warp_features::FeatureFlag;
use warpui_core::integration::{AssertionOutcome, TestStep};
use warpui_core::{SingletonEntity, async_assert};

use super::{Builder, new_builder};
use crate::util::{ShellRcType, append_to_rc_files_for_test};

mod file_edits;
mod permission_card;
pub use file_edits::*;
pub use permission_card::*;

const FAKE_MODEL_ID: &str = "fake-model";
const FAKE_PROVIDER_ID: &str = "fake-provider";

// ---------------------------------------------------------------------------
// The fake model provider
// ---------------------------------------------------------------------------

/// A local OpenAI-compatible chat-completions server. Every request body is recorded, and the
/// responder returns the SSE body for it, so a test can script a turn and read back exactly what
/// ZapNG's own agent sent.
struct FakeModel {
    base_url: String,
    requests: Arc<Mutex<Vec<Value>>>,
}

impl FakeModel {
    fn provider(&self) -> AgentProvider {
        let mut provider = AgentProvider::new_empty();
        provider.id = FAKE_PROVIDER_ID.to_owned();
        provider.name = "Fake provider".to_owned();
        provider.kind = AgentProviderKind::default();
        provider.api_type = AgentProviderApiType::OpenAi;
        provider.base_url = self.base_url.clone();
        provider.models = vec![AgentProviderModel::from_id(FAKE_MODEL_ID.to_owned())];
        provider.enabled = true;
        provider
    }

    fn model_id(&self) -> String {
        harness::byop_model_id(FAKE_PROVIDER_ID, FAKE_MODEL_ID)
    }
}

fn start_fake_model<F>(responder: F) -> FakeModel
where
    F: Fn(&Value) -> String + Send + Sync + 'static,
{
    let mut server = mockito::Server::new();
    let base_url = format!("{}/v1", server.url());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = requests.clone();
    server
        .mock("POST", Matcher::Regex(".*/chat/completions$".to_owned()))
        .with_header("content-type", "text/event-stream")
        .with_body_from_request(move |request| {
            let body = request.utf8_lossy_body().unwrap_or_default().to_string();
            let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            recorded.lock().unwrap().push(value.clone());
            responder(&value).into_bytes()
        })
        .create();
    // The server behind the handle lives for the whole test process.
    std::mem::forget(server);
    FakeModel { base_url, requests }
}

fn sse_event(value: Value) -> String {
    format!("data: {value}\n\n")
}

fn sse_text(text: &str) -> String {
    let chunk = json!({
        "id": "chatcmpl-fake",
        "object": "chat.completion.chunk",
        "created": 0,
        "model": FAKE_MODEL_ID,
        "choices": [{
            "index": 0,
            "delta": {"content": text},
            "finish_reason": null,
        }],
    });
    let finish = json!({
        "id": "chatcmpl-fake",
        "object": "chat.completion.chunk",
        "created": 0,
        "model": FAKE_MODEL_ID,
        "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
    });
    format!("{}{}data: [DONE]\n\n", sse_event(chunk), sse_event(finish))
}

fn sse_tool_call_read_files(path: &Path) -> String {
    let arguments = json!({
        "files": [{ "path": path.display().to_string(), "line_ranges": [] }],
    })
    .to_string();
    sse_tool_call_with("read_files", &arguments)
}

fn sse_tool_call_with(name: &str, arguments: &str) -> String {
    let chunk = json!({
        "id": "chatcmpl-fake",
        "object": "chat.completion.chunk",
        "created": 0,
        "model": FAKE_MODEL_ID,
        "choices": [{
            "index": 0,
            "delta": {
                "role": "assistant",
                "tool_calls": [{
                    "index": 0,
                    "id": "call_fake_tool",
                    "type": "function",
                    "function": {"name": name, "arguments": arguments},
                }],
            },
            "finish_reason": null,
        }],
    });
    let finish = json!({
        "id": "chatcmpl-fake",
        "object": "chat.completion.chunk",
        "created": 0,
        "model": FAKE_MODEL_ID,
        "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}],
    });
    format!("{}{}data: [DONE]\n\n", sse_event(chunk), sse_event(finish))
}

fn message_text(message: &Value) -> String {
    match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn last_user_message(body: &Value) -> String {
    body["messages"]
        .as_array()
        .and_then(|messages| {
            messages
                .iter()
                .rev()
                .find(|message| message["role"] == "user")
        })
        .map(message_text)
        .unwrap_or_default()
}

fn body_contains(body: &Value, needle: &str) -> bool {
    body["messages"].as_array().is_some_and(|messages| {
        messages
            .iter()
            .any(|message| message_text(message).contains(needle))
    })
}

fn is_agent_request(body: &Value) -> bool {
    body["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty())
}

fn has_tool_result(body: &Value) -> bool {
    body["messages"]
        .as_array()
        .is_some_and(|messages| messages.iter().any(|message| message["role"] == "tool"))
}

/// The default script: a plain answer, and after a tool call a final answer that mentions the
/// tool's output.
fn plain_reply(body: &Value) -> String {
    let user = last_user_message(body);
    if body_contains(body, "compaction engine") {
        std::thread::sleep(Duration::from_millis(750));
        return sse_text("COMPACTED SUMMARY FOR TEST");
    }
    sse_text(&format!("Fake answer to: {user}"))
}

fn read_tool_reply(
    path: Arc<Mutex<Option<PathBuf>>>,
) -> impl Fn(&Value) -> String + Send + Sync + 'static {
    move |body: &Value| {
        let user = last_user_message(body);
        if body_contains(body, "READ_TOOL") {
            if has_tool_result(body) {
                return sse_text("The tool read handover-tool-result.");
            }
            let path = path
                .lock()
                .unwrap()
                .clone()
                .expect("the tool file exists once setup has run");
            return sse_tool_call_read_files(&path);
        }
        if body_contains(body, "compaction engine") {
            std::thread::sleep(Duration::from_millis(750));
            return sse_text("COMPACTED SUMMARY FOR TEST");
        }
        sse_text(&format!("Fake answer to: {user}"))
    }
}

// ---------------------------------------------------------------------------
// The fake ACP adapter on PATH
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct AdapterLog {
    dir: Arc<Mutex<Option<PathBuf>>>,
    program: &'static str,
}

impl AdapterLog {
    fn path(&self) -> PathBuf {
        self.dir
            .lock()
            .unwrap()
            .as_ref()
            .expect("setup ran")
            .join(format!("{}.jsonl", self.program))
    }
}

#[derive(Clone)]
struct AcpSandbox {
    dir: Arc<Mutex<Option<PathBuf>>>,
    tool_file: Arc<Mutex<Option<PathBuf>>>,
    node: Option<PathBuf>,
    install_adapters: bool,
    /// Have the fake adapters ignore EOF on stdin and stay alive until signalled, like a real
    /// adapter that leaves a child process behind. The app must still evict it on a switch.
    linger_on_close: bool,
    /// Have the fake adapters ask for permissions of several kinds, which the test answers. The
    /// other tests run with auto-approve on.
    asks_questions: bool,
    /// Have the fake adapters edit files and go on after their turns, as the prompt says.
    edits_files: bool,
}

impl AcpSandbox {
    fn new() -> Self {
        Self {
            dir: Arc::new(Mutex::new(None)),
            tool_file: Arc::new(Mutex::new(None)),
            node: find_node_on_path(),
            install_adapters: true,
            linger_on_close: false,
            asks_questions: false,
            edits_files: false,
        }
    }

    fn without_adapters() -> Self {
        Self {
            install_adapters: false,
            ..Self::new()
        }
    }

    /// The adapters do not exit when their ACP connection closes; only the exit ladder's
    /// force-kill ends them.
    fn stubborn() -> Self {
        Self {
            linger_on_close: true,
            ..Self::new()
        }
    }

    fn asking() -> Self {
        Self {
            asks_questions: true,
            ..Self::new()
        }
    }

    fn editing() -> Self {
        Self {
            edits_files: true,
            ..Self::new()
        }
    }

    fn tool_file(&self) -> Arc<Mutex<Option<PathBuf>>> {
        self.tool_file.clone()
    }

    fn node_missing(&self) -> bool {
        self.node.is_none()
    }

    fn setup(&self, utils: &mut warpui_core::integration::TestSetupUtils) {
        let tool_file = utils.test_dir().join("tool-file.txt");
        fs::write(&tool_file, "tool-file-content-7f3a\n").expect("write the tool result file");
        *self.tool_file.lock().unwrap() = Some(tool_file);
        let dir = utils.test_dir().join("fake-acp");
        fs::create_dir_all(&dir).expect("create the fake ACP wrapper directory");
        // The driver runs the harness CLI's auth preflight before it reaches the adapter:
        // `claude auth status --json` and `codex login status`. Both count as logged in when the
        // command exits 0; these stubs answer exactly those two checks and fail anything else, so
        // no other CLI behaviour can leak into the test.
        let preflight_stub = "#!/bin/sh\ncase \"$*\" in\n  \"auth status --json\"|\"login status\") exit 0 ;;\nesac\nexit 1\n";
        write_executable(&dir.join("claude"), preflight_stub);
        write_executable(&dir.join("codex"), preflight_stub);
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/ai/agent_sdk/driver/harness/acp/testdata/fake_agent.mjs");
        let script = script.canonicalize().unwrap_or(script);
        if self.install_adapters {
            let Some(node) = self.node.clone() else {
                return;
            };
            for (program, session) in [
                ("claude-agent-acp", "sess_claude_fake"),
                ("codex-acp", "sess_codex_fake"),
            ] {
                write_wrapper(
                    &dir,
                    program,
                    &node,
                    &script,
                    &dir.join(format!("{program}.jsonl")),
                    &dir.join(format!("{program}.pid")),
                    session,
                    &self.adapter_flags(),
                );
            }
        }
        let old_path = std::env::var("PATH").unwrap_or_default();
        let path = if self.install_adapters {
            format!("{}:{old_path}", dir.display())
        } else {
            let sanitized = std::env::split_paths(&old_path)
                .filter(|directory| {
                    ![
                        "claude-agent-acp",
                        "claude-code-acp",
                        "codex-acp",
                        "claude",
                        "codex",
                    ]
                    .iter()
                    .any(|program| directory.join(program).exists())
                })
                .map(|directory| directory.display().to_string())
                .collect::<Vec<_>>()
                .join(":");
            format!("{}:{sanitized}", dir.display())
        };
        // The system's own startup files may put the installed programs in front again: on macOS
        // /etc/zprofile and /etc/profile run path_helper, which moves the directories of /etc/paths
        // and /etc/paths.d to the front of PATH. The files in the test's home are read after them,
        // so they set the whole PATH once more. bash, zsh and fish all take this line.
        append_to_rc_files_for_test(
            utils.test_dir(),
            format!("export PATH={}", shell_quote(Path::new(&path))),
            [ShellRcType::Bash, ShellRcType::Zsh, ShellRcType::Fish],
        );
        utils.set_env("PATH", Some(path));
        *self.dir.lock().unwrap() = Some(dir);
    }

    fn adapter_flags(&self) -> String {
        [
            (self.linger_on_close, " --linger-on-close"),
            (self.asks_questions, " --questions"),
            (self.edits_files, " --edits"),
        ]
        .into_iter()
        .filter_map(|(is_on, flag)| is_on.then_some(flag))
        .collect()
    }

    fn claude_log(&self) -> AdapterLog {
        AdapterLog {
            dir: self.dir.clone(),
            program: "claude-agent-acp",
        }
    }

    fn break_claude(&self) {
        let dir = self.dir.lock().unwrap().clone().expect("setup ran");
        let contents = format!(
            "#!/bin/sh\n: > {}\nexit 1\n",
            shell_quote(&self.broken_marker_path())
        );
        write_executable(&dir.join("claude-agent-acp"), &contents);
    }

    /// A file the broken adapter creates as it starts, before it exits.
    fn broken_marker_path(&self) -> PathBuf {
        self.dir
            .lock()
            .unwrap()
            .as_ref()
            .expect("setup ran")
            .join("claude-broken.marker")
    }

    fn pid_path(&self, program: &str) -> PathBuf {
        self.dir
            .lock()
            .unwrap()
            .as_ref()
            .expect("setup ran")
            .join(format!("{program}.pid"))
    }

    fn process_alive(&self, program: &str) -> bool {
        let path = self.pid_path(program);
        let Ok(contents) = fs::read_to_string(path) else {
            return false;
        };
        let Ok(pid) = contents.trim().parse::<i32>() else {
            return false;
        };
        #[cfg(unix)]
        {
            use nix::sys::signal::kill;
            use nix::unistd::Pid;
            kill(Pid::from_raw(pid), None).is_ok()
        }
        #[cfg(not(unix))]
        {
            let _ = pid;
            false
        }
    }
}

fn find_program_on_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        let candidate = directory.join(program);
        let Ok(metadata) = fs::metadata(&candidate) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }
        return Some(candidate);
    }
    None
}

fn find_node_on_path() -> Option<PathBuf> {
    find_program_on_path("node")
}

fn shell_quote(value: &Path) -> String {
    format!("'{}'", value.display().to_string().replace('\'', "'\\''"))
}

#[allow(clippy::too_many_arguments)]
fn write_wrapper(
    dir: &Path,
    program: &str,
    node: &Path,
    script: &Path,
    log: &Path,
    pid_file: &Path,
    session_id: &str,
    flags: &str,
) {
    let contents = format!(
        "#!/bin/sh\necho $$ > {}\nexec {} {} --request-log {} --session-id {} --resume --delay-ms 5{} \"$@\"\n",
        shell_quote(pid_file),
        shell_quote(node),
        shell_quote(script),
        shell_quote(log),
        session_id,
        flags,
    );
    write_executable(&dir.join(program), &contents);
}

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).expect("write wrapper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
            .expect("make wrapper executable");
    }
}

fn prompt_text(request: &Value) -> String {
    request["params"]["prompt"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|block| block["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Steps
// ---------------------------------------------------------------------------

fn install_fake_provider(fake: &FakeModel) -> TestStep {
    let provider = fake.provider();
    let model_id = fake.model_id();
    TestStep::new("Point ZapNG's own agent at the local fake provider").with_action(
        move |app, window_id, _| {
            let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
            let terminal_view_id = terminal_view.id();
            harness::install_test_provider(app, terminal_view_id, provider.clone(), &model_id);
            harness::allow_tool_execution(app);
            harness::allow_file_reads(app);
        },
    )
}

fn assert_provider_has_model(fake: &FakeModel) -> TestStep {
    let model_id = fake.model_id();
    TestStep::new("Wait for the fake provider's model to be available").add_named_assertion(
        "fake provider model is available",
        move |app, _| {
            async_assert!(
                harness::model_available(app, &model_id),
                "the test provider model should be available"
            )
        },
    )
}

fn submit_prompt(prompt: &'static str) -> TestStep {
    TestStep::new(&format!("Type and send {prompt:?}"))
        .with_typed_characters(&[prompt])
        .with_keystrokes(&["enter"])
        .set_timeout(Duration::from_secs(30))
}

fn wait_for_exchange(count: usize) -> TestStep {
    wait_for_exchange_within(count, Duration::from_secs(60))
}

fn wait_for_exchange_within(count: usize, timeout: Duration) -> TestStep {
    TestStep::new(&format!("Wait for {count} exchange(s)"))
        .set_timeout(timeout)
        .add_named_assertion(
            "conversation has the expected exchanges",
            move |app, window_id| {
                let terminal_view_id = terminal_view_id_for_step(app, window_id);
                let actual = exchange_count(app, terminal_view_id);
                async_assert!(
                    actual >= count,
                    "expected at least {count} exchanges, found {actual}"
                )
            },
        )
}

fn wait_for_conversation_text(needle: &'static str) -> TestStep {
    TestStep::new(&format!("Wait for the conversation to contain {needle:?}"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("conversation contains the text", move |app, window_id| {
            let terminal_view_id = terminal_view_id_for_step(app, window_id);
            let text = conversation_text(app, terminal_view_id);
            async_assert!(
                text.contains(needle),
                "conversation does not contain {needle:?}: {text}"
            )
        })
}

/// Waits for the latest turn's text to contain `needle`. Unlike `wait_for_conversation_text`,
/// this cannot be satisfied by an earlier turn the conversation was handed.
fn wait_for_last_exchange_text(needle: &'static str, timeout: Duration) -> TestStep {
    TestStep::new(&format!("Wait for the latest turn to contain {needle:?}"))
        .set_timeout(timeout)
        .add_named_assertion(
            "the latest turn contains the text",
            move |app, window_id| {
                let terminal_view_id = terminal_view_id_for_step(app, window_id);
                let text = last_exchange_text(app, terminal_view_id);
                async_assert!(
                    text.contains(needle),
                    "the latest turn does not contain {needle:?}: {text}"
                )
            },
        )
}

/// Waits for the latest turn to hold an agent answer, without depending on its wording.
fn wait_for_latest_answer(timeout: Duration) -> TestStep {
    TestStep::new("Wait for the latest agent answer")
        .set_timeout(timeout)
        .add_named_assertion("the latest turn has an answer", move |app, window_id| {
            let terminal_view_id = terminal_view_id_for_step(app, window_id);
            let text = last_exchange_text(app, terminal_view_id);
            // `format_for_copy` writes the user query first; an answer adds an `AGENT:` part.
            let answered = text
                .split_once("\n\nAGENT:\n")
                .is_some_and(|(_, answer)| !answer.trim().is_empty());
            async_assert!(answered, "the latest turn has no answer yet: {text}")
        })
}

fn assert_conversation_text_absent(needle: &'static str) -> TestStep {
    TestStep::new(&format!(
        "Assert the conversation does not contain {needle:?}"
    ))
    .add_named_assertion("conversation lacks the text", move |app, window_id| {
        let terminal_view_id = terminal_view_id_for_step(app, window_id);
        let text = conversation_text(app, terminal_view_id);
        async_assert!(
            !text.contains(needle),
            "conversation unexpectedly contains {needle:?}: {text}"
        )
    })
}

fn terminal_view_id_for_step(
    app: &mut warpui_core::App,
    window_id: warpui_core::WindowId,
) -> warpui_core::EntityId {
    single_terminal_view_for_tab(app, window_id, 0).id()
}

fn read_requests(log: &Path) -> Vec<Value> {
    fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
        .collect()
}

fn prompts(log: &Path) -> Vec<Value> {
    read_requests(log)
        .into_iter()
        .filter(|request| request["method"] == "session/prompt")
        .collect()
}

/// Waits until the adapter's log has `count` prompts whose text contains `needle`.
fn wait_for_adapter_prompt(log: AdapterLog, needle: &'static str, count: usize) -> TestStep {
    TestStep::new(&format!("Wait for the adapter to receive {needle:?}"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("adapter received the prompt", move |_, _| {
            let path = log.path();
            let matching = prompts(&path)
                .into_iter()
                .filter(|request| prompt_text(request).contains(needle))
                .count();
            async_assert!(
                matching >= count,
                "expected {count} prompt(s) containing {needle:?}, found {matching}: {:?}",
                prompts(&path)
            )
        })
}

fn assert_adapter_log_empty(log: AdapterLog) -> TestStep {
    TestStep::new("Assert no adapter was started").add_named_assertion(
        "the adapter request log is empty",
        move |_, _| {
            let requests = read_requests(&log.path());
            async_assert!(
                requests.is_empty(),
                "the adapter should not have started: {requests:?}"
            )
        },
    )
}

fn wait_for_process_exit(sandbox: AcpSandbox, program: &'static str) -> TestStep {
    TestStep::new(&format!("Wait for the previous {program} process to exit"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("the adapter process exited", move |_, _| {
            let alive = sandbox.process_alive(program);
            async_assert!(!alive, "the previous {program} process should have exited")
        })
}

fn wait_for_compaction() -> TestStep {
    TestStep::new("Wait for the conversation to be compacted")
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("compaction completed", move |app, window_id| {
            let terminal_view_id = terminal_view_id_for_step(app, window_id);
            let count = harness::completed_compactions(app, terminal_view_id);
            async_assert!(count >= 1, "expected a completed compaction, found {count}")
        })
}

fn terminal_text(app: &mut warpui_core::App, window_id: warpui_core::WindowId) -> String {
    let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
    terminal_view.read(app, |view, _| {
        let model = view.model.lock();
        model
            .block_list()
            .blocks()
            .iter()
            .map(|block| {
                format!(
                    "{}\n{}",
                    block.command_to_string(),
                    block.output_to_string()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn wait_for_terminal_text(needle: &'static str) -> TestStep {
    TestStep::new(&format!("Wait for the session to print {needle:?}"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("the session shows the notice", move |app, window_id| {
            let text = terminal_text(app, window_id);
            async_assert!(
                text.contains(needle),
                "the session does not contain {needle:?}: {text}"
            )
        })
}

fn input_text(app: &mut warpui_core::App, window_id: warpui_core::WindowId) -> String {
    let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
    terminal_view.read(app, |terminal, ctx| {
        terminal
            .input()
            .read(ctx, |input, ctx| input.buffer_text(ctx))
    })
}

fn wait_for_input_text(needle: &'static str) -> TestStep {
    TestStep::new(&format!(
        "Wait for the prompt {needle:?} to be back in the input"
    ))
    .set_timeout(Duration::from_secs(60))
    .add_named_assertion("the prompt is in the input", move |app, window_id| {
        let text = input_text(app, window_id);
        async_assert!(
            text.contains(needle),
            "the input does not contain {needle:?}: {text}"
        )
    })
}

fn choose_agent_from_footer(choice: TestHarness) -> TestStep {
    TestStep::new(&format!("Pick {choice:?} from the footer selector")).with_action(
        move |app, window_id, _| {
            let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
            let input = terminal_view.read(app, |terminal, _| terminal.input().clone());
            input.update(app, |input, ctx| {
                input.test_choose_agent_from_footer(choice.choice(), ctx);
            });
        },
    )
}

fn open_footer_menu() -> TestStep {
    TestStep::new("Open the footer agent selector").with_action(|app, window_id, _| {
        let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
        let input = terminal_view.read(app, |terminal, _| terminal.input().clone());
        input.update(app, |input, ctx| input.test_open_agent_footer_menu(ctx));
    })
}

fn footer_agent_label(app: &mut warpui_core::App, window_id: warpui_core::WindowId) -> String {
    let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
    terminal_view.read(app, |terminal, app| {
        terminal
            .input()
            .read(app, |input, app| input.test_agent_footer_label(app))
    })
}

/// The footer selector shows the agent the next message goes to, including a pending switch; the
/// banner is what says the switch has not taken effect yet.
fn assert_footer_agent_label(choice: TestHarness) -> TestStep {
    TestStep::new(&format!("Assert the footer selector shows {choice:?}")).add_named_assertion(
        "footer selector label",
        move |app, window_id| {
            let actual = footer_agent_label(app, window_id);
            let expected = match choice {
                TestHarness::ZapNG => "ZapNG Agent",
                TestHarness::Claude => "Claude Code",
                TestHarness::Codex => "Codex",
            };
            async_assert!(
                actual == expected,
                "expected the footer selector to show {expected:?}, found {actual:?}"
            )
        },
    )
}

fn dismiss_switch_banner() -> TestStep {
    TestStep::new("Dismiss the switch banner").with_action(|app, window_id, _| {
        let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
        let input = terminal_view.read(app, |terminal, _| terminal.input().clone());
        input.update(app, |input, ctx| input.test_dismiss_harness_banner(ctx));
    })
}

fn send_harness_command(choice: TestHarness) -> TestStep {
    let name = match choice {
        TestHarness::ZapNG => "/harness zapng",
        TestHarness::Claude => "/harness claude",
        TestHarness::Codex => "/harness codex",
    };
    TestStep::new(&format!("Type {name}"))
        .with_typed_characters(&[name])
        .with_keystrokes(&["enter"])
}

fn assert_pending_switch(choice: TestHarness, banner_visible: bool) -> TestStep {
    TestStep::new(&format!(
        "Assert {choice:?} is pending, banner {banner_visible}"
    ))
    .add_named_assertion("selection state", move |app, window_id| {
        let terminal_view_id = terminal_view_id_for_step(app, window_id);
        let Some(state) = state(app, terminal_view_id) else {
            return AssertionOutcome::immediate_failure("no conversation state".to_owned());
        };
        async_assert!(
            state.pending == Some(choice) && state.banner_visible == banner_visible,
            "unexpected pending state: {state:?}"
        )
    })
}

fn assert_current_agent(choice: TestHarness) -> TestStep {
    TestStep::new(&format!("Assert the conversation is on {choice:?}")).add_named_assertion(
        "current agent",
        move |app, window_id| {
            let terminal_view_id = terminal_view_id_for_step(app, window_id);
            let Some(state) = state(app, terminal_view_id) else {
                return AssertionOutcome::immediate_failure("no conversation state".to_owned());
            };
            async_assert!(
                state.current == Some(choice) && state.pending.is_none() && !state.banner_visible,
                "unexpected selection state: {state:?}"
            )
        },
    )
}

fn wait_for_provider_request(fake: &FakeModel, needle: &'static str) -> TestStep {
    let requests = fake.requests.clone();
    TestStep::new(&format!("Wait for the fake provider to see {needle:?}"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("provider received the turn", move |_, _| {
            let found = requests
                .lock()
                .unwrap()
                .iter()
                .any(|body| body_contains(body, needle));
            async_assert!(found, "the fake provider did not see {needle:?}")
        })
}

fn wait_for_provider_requests(fake: &FakeModel, count: usize) -> TestStep {
    let requests = fake.requests.clone();
    TestStep::new(&format!("Wait for {count} fake provider request(s)"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("provider request count", move |_, _| {
            let actual = requests.lock().unwrap().len();
            async_assert!(
                actual >= count,
                "expected {count} provider requests, found {actual}"
            )
        })
}

fn wait_for_compaction_request(fake: &FakeModel) -> TestStep {
    let requests = fake.requests.clone();
    TestStep::new("Wait for the fake provider's summary request")
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("summary request sent", move |_, _| {
            let found = requests
                .lock()
                .unwrap()
                .iter()
                .any(|body| body_contains(body, "compaction engine"));
            async_assert!(found, "the fake provider did not receive a summary request")
        })
}

fn assert_no_provider_request_contains(fake: &FakeModel, needle: &'static str) -> TestStep {
    let requests = fake.requests.clone();
    TestStep::new(&format!("Assert the fake provider never saw {needle:?}")).add_named_assertion(
        "provider did not receive the failed prompt",
        move |_, _| {
            let found = requests
                .lock()
                .unwrap()
                .iter()
                .any(|body| body_contains(body, needle));
            async_assert!(!found, "the fake provider should not have seen {needle:?}")
        },
    )
}

fn assert_selected_provider_request_prefix(fake: &FakeModel) -> TestStep {
    let requests = fake.requests.clone();
    TestStep::new("Assert the native request history is append-only").add_named_assertion(
        "the earlier request is a prefix of the later one",
        move |_, _| {
            let requests = requests.lock().unwrap().clone();
            let find = |needle: &str| {
                requests
                    .iter()
                    .find(|body| {
                        is_agent_request(body) && last_user_message(body).contains(needle)
                    })
                    .cloned()
            };
            let Some(before) = find("before the external turn") else {
                return AssertionOutcome::immediate_failure("missing the first native request".to_owned());
            };
            let Some(after) = find("after the external turn") else {
                return AssertionOutcome::immediate_failure("missing the second native request".to_owned());
            };
            let before_messages = before["messages"].as_array().cloned().unwrap_or_default();
            let after_messages = after["messages"].as_array().cloned().unwrap_or_default();
            let prefix_matches = after_messages.len() >= before_messages.len()
                && after_messages[..before_messages.len()] == before_messages[..];
            async_assert!(
                prefix_matches,
                "the earlier request's messages are not a prefix: before={before_messages:?} after={after_messages:?}"
            )
        },
    )
}

fn assert_external_turns_after_the_prefix(fake: &FakeModel) -> TestStep {
    let requests = fake.requests.clone();
    TestStep::new("Assert the external turn is in the next native request").add_named_assertion(
        "external turns follow the earlier history",
        move |_, _| {
            let requests = requests.lock().unwrap().clone();
            let Some(after) = requests
                .iter()
                .find(|body| {
                    is_agent_request(body)
                        && last_user_message(body).contains("after the external turn")
                })
                .cloned()
            else {
                return AssertionOutcome::immediate_failure(
                    "missing the second native request".to_owned(),
                );
            };
            let text = after["messages"]
                .as_array()
                .map(|messages| {
                    messages
                        .iter()
                        .map(message_text)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            async_assert!(
                text.contains("the external turn")
                    && text.contains("Hello from the fake ACP agent"),
                "the external turn is missing from the next native request: {text}"
            )
        },
    )
}

fn restored_user_query(text: &str) -> warp_multi_agent_api::Message {
    use warp_multi_agent_api as api;
    api::Message {
        id: "over-budget-user".to_owned(),
        task_id: "over-budget-task".to_owned(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(api::message::Message::UserQuery(api::message::UserQuery {
            query: text.to_owned(),
            ..Default::default()
        })),
        request_id: "over-budget-request".to_owned(),
        timestamp: None,
        fetched_memories: vec![],
    }
}

fn restored_agent_output(text: &str) -> warp_multi_agent_api::Message {
    use warp_multi_agent_api as api;
    api::Message {
        id: "over-budget-output".to_owned(),
        task_id: "over-budget-task".to_owned(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(api::message::Message::AgentOutput(
            api::message::AgentOutput {
                text: text.to_owned(),
            },
        )),
        request_id: "over-budget-request".to_owned(),
        timestamp: None,
        fetched_memories: vec![],
    }
}

fn load_over_budget_conversation() -> TestStep {
    TestStep::new("Load a conversation over the handover budget").with_action(
        |app, window_id, _| {
            use warp_multi_agent_api as api;
            // Roughly 125k tokens, over the 100k handover limit.
            let huge = "over-budget-context ".repeat(25_000);
            let data = api::ConversationData {
                tasks: vec![api::Task {
                    id: "over-budget-task".to_owned(),
                    messages: vec![
                        restored_user_query("an old question that the summary will replace"),
                        restored_agent_output(&huge),
                    ],
                    dependencies: None,
                    description: String::new(),
                    summary: String::new(),
                    server_data: String::new(),
                }],
                ..Default::default()
            };
            let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
            terminal_view.update(app, |view, ctx| {
                view.load_conversation_from_tasks(data, ctx);
            });
        },
    )
}

/// Copies the app's log and the fake adapters' request logs into the test's artifacts directory.
/// The driver runs this before it clears HOME and deletes the test directory, so a failed run
/// keeps the evidence that only lives there.
fn copy_test_logs_to_artifacts(utils: &mut warpui_core::integration::TestSetupUtils) {
    let Some(artifacts) = utils.artifacts_dir().map(Path::to_path_buf) else {
        return;
    };
    if let Ok(app_log) = warp_logging::log_file_path()
        && let Some(log_dir) = app_log.parent()
        && let Ok(entries) = fs::read_dir(log_dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.starts_with("warp_integration")
                && path.is_file()
                && let Err(error) = fs::copy(&path, artifacts.join(name))
            {
                log::warn!("Could not copy the app log {name}: {error}");
            }
        }
    }
    let fake_acp = utils.test_dir().join("fake-acp");
    if let Ok(entries) = fs::read_dir(&fake_acp) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if (name.ends_with(".jsonl") || name.ends_with(".pid"))
                && path.is_file()
                && let Err(error) = fs::copy(&path, artifacts.join(name))
            {
                log::warn!("Could not copy the adapter log {name}: {error}");
            }
        }
    }
}

/// ZapNG's default build enables the Agent View and agent-harness features. Integration tests
/// pick per-test feature flags explicitly, so enable the ones this lane drives rather than depend
/// on the build configuration the test binary happens to have.
fn enable_agent_choice_features() {
    FeatureFlag::AgentView.set_enabled(true);
    FeatureFlag::AgentViewBlockContext.set_enabled(true);
    FeatureFlag::AgentViewPromptChip.set_enabled(true);
    FeatureFlag::AgentViewConversationListView.set_enabled(true);
    FeatureFlag::AgentMode.set_enabled(true);
    FeatureFlag::AgentHarness.set_enabled(true);
    FeatureFlag::AcpHarness.set_enabled(true);
}

fn agent_choice_builder() -> Builder {
    // The integration binary calls run_integration_test directly, not warp::run, so nothing has
    // initialized the translation loader. These tests read and assert the notices' English text.
    warp::i18n::init(Some("en"));
    enable_agent_choice_features();
    new_builder().with_cleanup(copy_test_logs_to_artifacts)
}

fn harness_builder(sandbox: AcpSandbox, fake: &FakeModel) -> Builder {
    let setup_sandbox = sandbox.clone();
    let skip_sandbox = sandbox.clone();
    let auto_approves = !sandbox.asks_questions && !sandbox.edits_files;
    agent_choice_builder()
        .set_should_run_test(move || {
            let needs_node = skip_sandbox.install_adapters && skip_sandbox.node_missing();
            if needs_node {
                println!("skipping the harness test: node is not on PATH");
            }
            !needs_node
        })
        .with_setup(move |utils| setup_sandbox.setup(utils))
        .with_step(
            warp::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab(0),
        )
        .with_step(install_fake_provider(fake))
        .with_step(
            TestStep::new("Answer permission requests by auto-approve").with_action(
                move |app, window_id, _| {
                    if auto_approves {
                        let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
                        harness::auto_approve_new_conversations(app, terminal_view.id());
                    }
                },
            ),
        )
        .with_step(assert_provider_has_model(fake))
}

/// A one-way gate the fake provider blocks on, so the test can act while a turn is in flight.
#[derive(Clone, Default)]
struct Gate {
    state: Arc<(Mutex<bool>, Condvar)>,
}

impl Gate {
    fn wait(&self) {
        let (lock, condvar) = &*self.state;
        let mut released = lock.lock().unwrap();
        while !*released {
            released = condvar.wait(released).unwrap();
        }
    }

    fn release(&self) {
        let (lock, condvar) = &*self.state;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
}

fn wait_for_recorded_session() -> TestStep {
    TestStep::new("Wait for the external session to be recorded")
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("the session was recorded", move |app, window_id| {
            let terminal_view_id = terminal_view_id_for_step(app, window_id);
            let recorded = harness::session_recorded(app, terminal_view_id, TestHarness::Claude);
            async_assert!(recorded, "the Claude session should be recorded")
        })
}

fn wait_for_broken_adapter(sandbox: AcpSandbox) -> TestStep {
    TestStep::new("Wait for the broken Claude adapter to start")
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("the adapter was started", move |_, _| {
            let marker = sandbox.broken_marker_path();
            async_assert!(
                marker.exists(),
                "the Claude adapter never started (no {})",
                marker.display()
            )
        })
}

fn wait_for_process_alive(sandbox: AcpSandbox, program: &'static str) -> TestStep {
    TestStep::new(&format!("Wait for {program} to start"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("the adapter process is running", move |_, _| {
            let alive = sandbox.process_alive(program);
            async_assert!(alive, "{program} should be running")
        })
}

fn set_default_agent_value(agent: AgentHarnessDefault) -> TestStep {
    TestStep::new(&format!("Set the default agent to {agent:?}")).with_action(move |app, _, _| {
        harness::set_default_agent(app, agent);
    })
}

fn set_default_agent(agent: AgentHarnessDefault) -> TestStep {
    TestStep::new(&format!(
        "Choose {} as the default agent",
        agent.display_name()
    ))
    .with_action(move |app, window_id, _| {
        settings_view(app, window_id).update(app, |view, ctx| {
            view.test_dispatch_ai_page_action(AISettingsPageAction::SetDefaultAgent(agent), ctx);
        });
    })
    .add_named_assertion("the default agent setting is stored", move |app, _| {
        let stored = app.read(|ctx| *AISettings::as_ref(ctx).agent_harness_default.value());
        async_assert!(
            stored == agent,
            "expected the default agent to be {agent:?}, found {stored:?}"
        )
    })
}

/// The directory named by `ZAP_NG_E2E_REAL_ACP_BIN`, when the opt-in real-adapter test is enabled.
fn real_acp_bin_dir() -> Option<PathBuf> {
    std::env::var_os("ZAP_NG_E2E_REAL_ACP_BIN")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn app_log_text() -> String {
    warp_logging::log_file_path()
        .ok()
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default()
}

/// How many ACP sessions the app created and resumed so far. The real adapter has no request log,
/// so the app's own session lines are where a test can see `session/resume` rather than
/// `session/new`.
fn app_log_session_counts() -> (usize, usize) {
    let text = app_log_text();
    let count = |word: &str| {
        text.lines()
            .filter(|line| line.contains("ACP session ") && line.contains(word))
            .count()
    };
    (count(" created"), count(" resumed"))
}

fn remember_session_counts(
    cell: std::sync::Arc<Mutex<Option<(usize, usize)>>>,
    harness: TestHarness,
) -> TestStep {
    TestStep::new(&format!("Remember the {harness:?} session log")).with_action(move |_, _, _| {
        *cell.lock().unwrap() = Some(app_log_session_counts());
    })
}

fn assert_harness_resumed(
    before: std::sync::Arc<Mutex<Option<(usize, usize)>>>,
    harness: TestHarness,
) -> TestStep {
    TestStep::new(&format!(
        "Assert {harness:?} resumed its session instead of starting a new one"
    ))
    .add_named_assertion("the adapter was asked to resume", move |_, _| {
        let Some(before) = *before.lock().unwrap() else {
            return AssertionOutcome::immediate_failure(
                "the session counts were not recorded".to_owned(),
            );
        };
        let after = app_log_session_counts();
        async_assert!(
            after.1 > before.1 && after.0 == before.0,
            "expected a resumed {harness:?} session and no new one, before={before:?} after={after:?}"
        )
    })
}

/// The request that sent "back" to ZapNG's own agent must carry the harness turn: the question it
/// answered and its answer.
fn assert_provider_saw_harness_turn(fake: &FakeModel, harness: TestHarness) -> TestStep {
    let requests = fake.requests.clone();
    TestStep::new(&format!(
        "Assert the {harness:?} turn is in the next native request"
    ))
    .add_named_assertion("the native history holds the harness turn", move |_, _| {
        let requests = requests.lock().unwrap().clone();
        let Some(body) = requests
            .iter()
            .find(|body| last_user_message(body).contains("back"))
        else {
            return AssertionOutcome::immediate_failure(format!(
                "the fake provider never saw the prompt after the {harness:?} turn"
            ));
        };
        let Some(messages) = body["messages"].as_array() else {
            return AssertionOutcome::immediate_failure(
                "the native request has no messages".to_owned(),
            );
        };
        let question = "Which word did I ask you to remember?";
        let Some(question_index) = messages
            .iter()
            .position(|message| message_text(message).contains(question))
        else {
            return AssertionOutcome::immediate_failure(format!(
                "the {harness:?} question is missing from the next native request: {messages:?}"
            ));
        };
        let answer_holds = messages
            .iter()
            .skip(question_index + 1)
            .any(|message| message_text(message).contains("PINEAPPLE"));
        async_assert!(
            answer_holds,
            "the {harness:?} answer is missing from the next native request: {messages:?}"
        )
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

/// The ACP adapter binary each real-harness test needs in `ZAP_NG_E2E_REAL_ACP_BIN`.
fn real_adapter_program(harness: TestHarness) -> &'static str {
    match harness {
        TestHarness::Claude => "claude-agent-acp",
        TestHarness::Codex => "codex-acp",
        TestHarness::ZapNG => unreachable!("ZapNG's own agent has no ACP adapter"),
    }
}

/// The installed CLI each ACP adapter should drive.
fn real_cli_program(harness: TestHarness) -> &'static str {
    match harness {
        TestHarness::Claude => "claude",
        TestHarness::Codex => "codex",
        TestHarness::ZapNG => unreachable!("ZapNG's own agent has no CLI"),
    }
}

fn real_test_name(harness: TestHarness) -> &'static str {
    match harness {
        TestHarness::Claude => "test_agent_choice_real_claude",
        TestHarness::Codex => "test_agent_choice_real_codex",
        TestHarness::ZapNG => unreachable!("ZapNG's own agent has no real-harness test"),
    }
}

/// Copies `source` into the test's config directory. `.claude.json` holds the account and
/// onboarding state; a copy keeps the user's real file untouched.
fn copy_file(source: &Path, destination: &Path) {
    fs::copy(source, destination).unwrap_or_else(|error| {
        panic!(
            "copy {} to {}: {error}",
            source.display(),
            destination.display()
        )
    });
}

/// Links `source` into the test's config directory. Used for the login credentials so the real
/// login is used without copying a secret into the test tree.
fn link_file(source: &Path, destination: &Path) {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(source, destination).unwrap_or_else(|error| {
            panic!(
                "link {} to {}: {error}",
                source.display(),
                destination.display()
            )
        });
    }
    #[cfg(not(unix))]
    {
        copy_file(source, destination);
    }
}

/// Gives Claude Code the real login while HOME points at the test's temporary directory.
///
/// Claude Code reads its account and onboarding state from `$CLAUDE_CONFIG_DIR/.claude.json`
/// (or `$HOME/.claude.json` when the variable is unset), its configuration and transcripts from
/// `$CLAUDE_CONFIG_DIR` (or `$HOME/.claude`), and its OAuth credentials from
/// `$CLAUDE_CONFIG_DIR/.credentials.json`. The macOS keychain item did not authenticate a process
/// whose config directory was not the user's; the credentials file did. A temporary config
/// directory therefore gets a copy of `.claude.json` and a link to the real `.credentials.json`,
/// so no secret is copied and the test session's own files stay under HOME.
fn prepare_claude_login(original_home: &Path, test_dir: &Path) -> PathBuf {
    let config_dir = test_dir.join("claude-config");
    fs::create_dir_all(&config_dir).expect("create the test's Claude config directory");
    // Respect a CLAUDE_CONFIG_DIR the test process was started with, as the CLI does. With the
    // variable set, Claude Code keeps `.claude.json` inside that directory rather than at HOME.
    let original_config_dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from);
    let global_config = original_config_dir.as_ref().map_or_else(
        || original_home.join(".claude.json"),
        |dir| dir.join(".claude.json"),
    );
    assert!(
        global_config.is_file(),
        "Claude Code has no {}; `claude auth status --json` must report a real login first",
        global_config.display()
    );
    copy_file(&global_config, &config_dir.join(".claude.json"));
    let credentials = original_config_dir
        .unwrap_or_else(|| original_home.join(".claude"))
        .join(".credentials.json");
    assert!(
        credentials.is_file(),
        "Claude Code has no {}; the test needs the real subscription login",
        credentials.display()
    );
    link_file(&credentials, &config_dir.join(".credentials.json"));
    config_dir
}

/// Points the app and the adapter at the installed CLI and the real login for `harness`.
fn configure_real_harness(
    harness: TestHarness,
    adapter_dir: &Path,
    utils: &mut warpui_core::integration::TestSetupUtils,
) {
    // The test process' PATH is the one the test was started with: it must contain the real CLI
    // (and its `node`). No fake CLI is installed beside either binary.
    let cli_name = real_cli_program(harness);
    let cli = find_program_on_path(cli_name).unwrap_or_else(|| {
        panic!("ZAP_NG_E2E_REAL_ACP_BIN is set but the real `{cli_name}` CLI is not on PATH")
    });
    let cli_dir = cli
        .parent()
        .unwrap_or_else(|| panic!("{cli_name} has a parent directory"));
    // The CLI found on the original PATH wins over any same-named shim the adapter package
    // ships; the adapter directory comes next so its adapter is the one used.
    let original_path = std::env::var_os("PATH").unwrap_or_default();
    let path = format!(
        "{}:{}:{}",
        cli_dir.display(),
        adapter_dir.display(),
        original_path.to_string_lossy()
    );
    utils.set_env("PATH", Some(path));

    // The test framework points HOME at a temporary directory. Keep the real login by pointing
    // each CLI's own configuration at the one the test process was started with.
    let original_home = std::env::var_os("ORIGINAL_HOME")
        .expect("Integration tests set ORIGINAL_HOME before their setup runs");
    let original_home = PathBuf::from(original_home);
    match harness {
        TestHarness::Codex => {
            let codex_home = original_home.join(".codex");
            utils.set_env("CODEX_HOME", Some(codex_home.display().to_string()));
        }
        TestHarness::Claude => {
            let config_dir = prepare_claude_login(&original_home, &utils.test_dir());
            utils.set_env("CLAUDE_CONFIG_DIR", Some(config_dir.display().to_string()));
            // Without this the adapter runs the CLI it ships, not the installed one.
            utils.set_env("CLAUDE_CODE_EXECUTABLE", Some(cli.display().to_string()));
            // The test uses the subscription login, never an API key inherited from the runner.
            utils.set_env("ANTHROPIC_API_KEY", None::<&str>);
        }
        TestHarness::ZapNG => unreachable!("ZapNG's own agent has no ACP adapter"),
    }
}

/// The one real-adapter scenario, shared by the Codex and Claude tests.
///
/// Skipped unless `ZAP_NG_E2E_REAL_ACP_BIN` names the directory holding this harness's adapter.
/// Every turn spends real quota, so the scenario is one native turn, the handover question, the
/// switch back, and a resumed harness session that must remember the first prompt.
fn real_harness_scenario(harness: TestHarness) -> Builder {
    let adapter_dir = real_acp_bin_dir();
    let adapter_program = real_adapter_program(harness);
    let adapter_present = adapter_dir
        .as_ref()
        .is_some_and(|dir| dir.join(adapter_program).is_file());
    if !adapter_present {
        match adapter_dir.as_ref() {
            Some(dir) => println!(
                "skipping {}: {} does not hold the real {adapter_program}",
                real_test_name(harness),
                dir.display()
            ),
            None => println!(
                "skipping {}: ZAP_NG_E2E_REAL_ACP_BIN is not set",
                real_test_name(harness)
            ),
        }
    }
    // `with_setup` runs even when the test is skipped, so only configure an adapter that exists.
    let setup_adapter_dir = if adapter_present {
        adapter_dir.clone()
    } else {
        None
    };
    let fake = start_fake_model(plain_reply);
    let baseline = Arc::new(Mutex::new(None));
    agent_choice_builder()
        .set_should_run_test(move || adapter_present)
        .with_setup(move |utils| {
            let Some(adapter_dir) = setup_adapter_dir.as_ref() else {
                return;
            };
            configure_real_harness(harness, adapter_dir, utils);
        })
        .with_step(
            warp::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab(0),
        )
        .with_step(install_fake_provider(&fake))
        .with_step(assert_provider_has_model(&fake))
        .with_step(enter_agent_view())
        // A native turn so the handover has something the harness must remember.
        .with_step(submit_prompt("Remember the word PINEAPPLE."))
        .with_step(wait_for_exchange_within(1, Duration::from_secs(180)))
        .with_step(wait_for_conversation_text(
            "Fake answer to: Remember the word PINEAPPLE.",
        ))
        // Hand the conversation to the real harness; its answer proves the handover arrived.
        .with_step(send_harness_command(harness))
        .with_step(submit_prompt(
            "Which word did I ask you to remember? Reply with that word only.",
        ))
        // Wait for the harness turn to exist first, or the earlier native answer's PINEAPPLE
        // would satisfy the check.
        .with_step(wait_for_exchange_within(2, Duration::from_secs(180)))
        .with_step(wait_for_last_exchange_text(
            "PINEAPPLE",
            Duration::from_secs(180),
        ))
        // Back to ZapNG's own agent: its next request must carry the harness turn.
        .with_step(choose_agent_from_footer(TestHarness::ZapNG))
        .with_step(submit_prompt("back"))
        .with_step(wait_for_provider_request(&fake, "back"))
        .with_step(assert_provider_saw_harness_turn(&fake, harness))
        // A second run must reopen the recorded session; a new session would not remember the
        // first native prompt.
        .with_step(remember_session_counts(baseline.clone(), harness))
        .with_step(send_harness_command(harness))
        .with_step(submit_prompt(
            "What was the very first thing I asked you in this session? One short sentence.",
        ))
        .with_step(wait_for_exchange_within(4, Duration::from_secs(180)))
        .with_step(wait_for_latest_answer(Duration::from_secs(180)))
        .with_step(assert_harness_resumed(baseline, harness))
}

/// Opt-in end-to-end test against the real Codex ACP adapter and the real Codex login.
pub fn test_agent_choice_real_codex() -> Builder {
    real_harness_scenario(TestHarness::Codex)
}

/// Opt-in end-to-end test against the real Claude Code ACP adapter, the installed Claude Code
/// CLI, and the real claude.ai subscription login.
pub fn test_agent_choice_real_claude() -> Builder {
    real_harness_scenario(TestHarness::Claude)
}

/// The default-agent setting is on the AI settings page, search finds it, and every value the
/// dropdown offers is stored.
pub fn test_agent_choice_default_agent_setting() -> Builder {
    agent_choice_builder()
        .with_step(
            warp::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab(0),
        )
        // The default-agent dropdown is the first row of the ZapNG Agent page, so searching from
        // that page must find it there (it is no longer part of the Agent Profiles page).
        .with_step(open_settings_page(SettingsSection::WarpAgent))
        .with_step(type_settings_search("default agent"))
        .with_step(assert_settings_section(SettingsSection::WarpAgent))
        .with_step(assert_settings_widget_rendered(
            agent_harness_default_widget_id(),
            true,
        ))
        .with_step(set_default_agent(AgentHarnessDefault::ZapNG))
        .with_step(set_default_agent(AgentHarnessDefault::Claude))
        .with_step(set_default_agent(AgentHarnessDefault::Codex))
        .with_step(set_default_agent(AgentHarnessDefault::AskEveryTime))
}

/// With "Ask every time", a new conversation waits for the picker; after the choice is made the
/// picker is gone and the choice is the conversation's agent.
pub fn test_agent_choice_ask_every_time_picker_new_conversation() -> Builder {
    let fake = start_fake_model(plain_reply);
    agent_choice_builder()
        .with_step(
            warp::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab(0),
        )
        .with_step(install_fake_provider(&fake))
        .with_step(assert_provider_has_model(&fake))
        .with_step(set_default_agent_value(AgentHarnessDefault::AskEveryTime))
        .with_step(enter_agent_view())
        .with_step(
            TestStep::new("Assert the new conversation is asking").add_named_assertion(
                "the picker is waiting",
                |app, window_id| {
                    let terminal_view_id = terminal_view_id_for_step(app, window_id);
                    let asking = state(app, terminal_view_id).is_some_and(|state| state.asking);
                    async_assert!(asking, "the new conversation should ask for an agent")
                },
            ),
        )
        .with_step(
            TestStep::new("Answer the picker with ZapNG's own agent").with_action(
                |app, window_id, _| {
                    let terminal_view_id = terminal_view_id_for_step(app, window_id);
                    harness::answer_ask(app, terminal_view_id, TestHarness::ZapNG.choice());
                },
            ),
        )
        .with_step(
            TestStep::new("Assert the picker is gone").add_named_assertion(
                "the picker was answered",
                |app, window_id| {
                    let terminal_view_id = terminal_view_id_for_step(app, window_id);
                    let state = state(app, terminal_view_id).expect("conversation state");
                    async_assert!(
                        !state.asking && state.current == Some(TestHarness::ZapNG),
                        "unexpected state after answering the picker: {state:?}"
                    )
                },
            ),
        )
        // A conversation that has started is not asked about again.
        .with_step(submit_prompt("start the conversation"))
        .with_step(wait_for_exchange(1))
        .with_step(
            TestStep::new("Assert a started conversation is not asked about").add_named_assertion(
                "the picker does not return",
                |app, window_id| {
                    let terminal_view_id = terminal_view_id_for_step(app, window_id);
                    let state = state(app, terminal_view_id).expect("conversation state");
                    async_assert!(
                        !state.asking && state.current == Some(TestHarness::ZapNG),
                        "unexpected state after the first turn: {state:?}"
                    )
                },
            ),
        )
}

/// The footer selector and `/harness` both leave the switch pending with a dismissible banner.
/// Nothing starts until the next prompt, choosing the current agent cancels, and the next prompt
/// starts the adapter and takes the banner away.
pub fn test_agent_choice_switch_from_footer_and_harness() -> Builder {
    let sandbox = AcpSandbox::new();
    let fake = start_fake_model(plain_reply);
    let claude_log = sandbox.claude_log();
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(submit_prompt("first native turn"))
        .with_step(wait_for_exchange(1))
        .with_step(wait_for_conversation_text(
            "Fake answer to: first native turn",
        ))
        .with_step(assert_adapter_log_empty(claude_log.clone()))
        .with_step(send_harness_command(TestHarness::Claude))
        .with_step(assert_pending_switch(TestHarness::Claude, true))
        // The selector shows the agent just chosen; the banner is what says it is pending.
        .with_step(assert_footer_agent_label(TestHarness::Claude))
        .with_step(assert_adapter_log_empty(claude_log.clone()))
        .with_step(
            TestStep::new("Capture the pending-switch banner")
                .with_take_screenshot("agent-choice-switch-banner.png")
                .set_post_step_pause(Duration::from_secs(1)),
        )
        .with_step(dismiss_switch_banner())
        .with_step(assert_pending_switch(TestHarness::Claude, false))
        // Choosing the current agent again cancels the pending switch entirely.
        .with_step(choose_agent_from_footer(TestHarness::ZapNG))
        .with_step(assert_current_agent(TestHarness::ZapNG))
        // Choosing the current agent again cancels the switch, so the selector shows it again.
        .with_step(assert_footer_agent_label(TestHarness::ZapNG))
        .with_step(assert_adapter_log_empty(claude_log.clone()))
        // The same pending switch, this time from the footer selector.
        .with_step(open_footer_menu())
        .with_step(
            TestStep::new("Assert the footer agent menu is open").add_named_assertion(
                "the selector menu is open",
                |app, window_id| {
                    let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
                    let open = terminal_view.read(app, |terminal, ctx| {
                        terminal
                            .input()
                            .read(ctx, |input, ctx| input.test_agent_footer_menu_is_open(ctx))
                    });
                    async_assert!(open, "the footer agent menu should be open")
                },
            ),
        )
        .with_step(
            TestStep::new("Capture the open footer agent selector")
                .with_take_screenshot("agent-choice-footer-selector-menu.png")
                .set_post_step_pause(Duration::from_secs(1)),
        )
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(assert_pending_switch(TestHarness::Claude, true))
        .with_step(assert_footer_agent_label(TestHarness::Claude))
        .with_step(submit_prompt("switch now"))
        .with_step(wait_for_adapter_prompt(claude_log, "switch now", 1))
        .with_step(assert_current_agent(TestHarness::Claude))
}

/// A prompt queued while ZapNG's own agent answers carries the switch made in the meantime: it
/// goes to the new agent when it fires, not to the one that was answering.
pub fn test_agent_choice_queued_prompt_carries_switch() -> Builder {
    let sandbox = AcpSandbox::new();
    let claude_log = sandbox.claude_log();
    let gate = Gate::default();
    let responder_gate = gate.clone();
    let fake = start_fake_model(move |body: &Value| {
        if last_user_message(body).contains("first held turn") && !has_tool_result(body) {
            responder_gate.wait();
        }
        plain_reply(body)
    });
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(
            TestStep::new("Queue prompts while the agent is answering").with_action(|app, _, _| {
                harness::set_prompt_submission_mode(app, PromptSubmissionMode::Queue);
            }),
        )
        .with_step(submit_prompt("first held turn"))
        .with_step(wait_for_provider_requests(&fake, 1))
        .with_step(submit_prompt("queued prompt goes to claude"))
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(assert_pending_switch(TestHarness::Claude, true))
        .with_step(assert_adapter_log_empty(claude_log.clone()))
        .with_step(
            TestStep::new("Let the held turn finish").with_action(move |_, _, _| {
                gate.release();
            }),
        )
        .with_step(wait_for_adapter_prompt(
            claude_log,
            "queued prompt goes to claude",
            1,
        ))
        .with_step(assert_current_agent(TestHarness::Claude))
}

/// A new agent receives what ZapNG's own agent saw: the user prompt, the answer, and the tool
/// call with its result, each exactly once.
pub fn test_agent_choice_handover_after_tool_call() -> Builder {
    let sandbox = AcpSandbox::new();
    let claude_log = sandbox.claude_log();
    let fake = start_fake_model(read_tool_reply(sandbox.tool_file()));
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(submit_prompt("first native turn READ_TOOL"))
        .with_step(wait_for_exchange(1))
        .with_step(wait_for_conversation_text(
            "The tool read handover-tool-result.",
        ))
        .with_step(send_harness_command(TestHarness::Claude))
        .with_step(submit_prompt("handover please"))
        .with_step(wait_for_adapter_prompt(
            claude_log.clone(),
            "handover please",
            1,
        ))
        .with_step(
            TestStep::new("Assert the handover holds each turn once").add_named_assertion(
                "the adapter got the whole conversation",
                move |_, _| {
                    let prompts = prompts(&claude_log.path());
                    let Some(prompt) = prompts.last() else {
                        return AssertionOutcome::immediate_failure("no prompt sent".to_owned());
                    };
                    let text = prompt_text(prompt);
                    let cases = [
                        ("USER:\nfirst native turn READ_TOOL", "user prompt"),
                        ("TOOL CALL read_files", "tool call"),
                        ("TOOL RESULT [call_fake_tool]", "tool result"),
                        ("tool-file-content-7f3a", "tool output"),
                        ("handover please", "new prompt"),
                    ];
                    for (needle, what) in cases {
                        let count = text.matches(needle).count();
                        if count != 1 {
                            return AssertionOutcome::immediate_failure(format!(
                                "the handover has {count} copies of the {what} ({needle:?}): {text}"
                            ));
                        }
                    }
                    async_assert!(true, "handover complete")
                },
            ),
        )
}

/// After a completed compaction the handover starts with the summary, and no turn the summary
/// replaced is sent again.
pub fn test_agent_choice_handover_after_compaction() -> Builder {
    let sandbox = AcpSandbox::new();
    let claude_log = sandbox.claude_log();
    let fake = start_fake_model(plain_reply);
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(submit_prompt("first question before compaction"))
        .with_step(wait_for_exchange(1))
        .with_step(submit_prompt("second question before compaction"))
        .with_step(wait_for_exchange(2))
        .with_step(submit_prompt("/compact"))
        .with_step(wait_for_compaction())
        .with_step(send_harness_command(TestHarness::Claude))
        .with_step(submit_prompt("after compaction"))
        .with_step(wait_for_adapter_prompt(
            claude_log.clone(),
            "after compaction",
            1,
        ))
        .with_step(
            TestStep::new("Assert the handover starts with the summary").add_named_assertion(
                "the checkpoint opens the handover",
                move |_, _| {
                    let prompts = prompts(&claude_log.path());
                    let Some(prompt) = prompts.last() else {
                        return AssertionOutcome::immediate_failure("no prompt sent".to_owned());
                    };
                    let text = prompt_text(prompt);
                    if !text.trim_start().starts_with(
                        "This is an automatically generated checkpoint condensing an earlier span",
                    ) {
                        return AssertionOutcome::immediate_failure(format!(
                            "the handover does not start with the checkpoint: {text}"
                        ));
                    }
                    if !text.contains("<compacted-summary>")
                        || !text.contains("COMPACTED SUMMARY FOR TEST")
                    {
                        return AssertionOutcome::immediate_failure(format!(
                            "the summary is missing: {text}"
                        ));
                    }
                    if text.contains("first question before compaction") {
                        return AssertionOutcome::immediate_failure(format!(
                            "a summarized turn was sent again: {text}"
                        ));
                    }
                    async_assert!(true, "the summary replaced the old turns")
                },
            ),
        )
}

/// Switching away and back to the same external agent resumes its session and hands over only
/// what it missed.
pub fn test_agent_choice_switch_back_resumes_session() -> Builder {
    // The fake adapter ignores EOF on stdin, as a real adapter can: only ending its run on the
    // switch and forcing the leftover bridge out makes the second start's preflight run.
    let sandbox = AcpSandbox::stubborn();
    let claude_log = sandbox.claude_log();
    let fake = start_fake_model(plain_reply);
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(submit_prompt("before the external turn"))
        .with_step(wait_for_exchange(1))
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("external first"))
        .with_step(wait_for_adapter_prompt(
            claude_log.clone(),
            "external first",
            1,
        ))
        .with_step(wait_for_exchange(2))
        .with_step(wait_for_recorded_session())
        .with_step(send_harness_command(TestHarness::ZapNG))
        .with_step(submit_prompt("native between"))
        .with_step(wait_for_provider_request(&fake, "native between"))
        .with_step(wait_for_exchange(3))
        .with_step(wait_for_conversation_text("Fake answer to: native between"))
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("external second"))
        .with_step(wait_for_adapter_prompt(
            claude_log.clone(),
            "external second",
            1,
        ))
        .with_step(
            TestStep::new("Assert the adapter resumed and got only the missed turn")
                .add_named_assertion("the session was resumed", move |_, _| {
                    let requests = read_requests(&claude_log.path());
                    if !requests
                        .iter()
                        .any(|request| request["method"] == "session/resume")
                    {
                        return AssertionOutcome::immediate_failure(format!(
                            "the adapter did not resume its session: {requests:?}"
                        ));
                    }
                    let second = prompts(&claude_log.path())
                        .into_iter()
                        .rfind(|request| prompt_text(request).contains("external second"));
                    let Some(second) = second else {
                        return AssertionOutcome::immediate_failure("no second prompt".to_owned());
                    };
                    let text = prompt_text(&second);
                    let conditions = [
                        (text.contains("native between"), "the missed native turn"),
                        (
                            text.contains("USER:\nnative between")
                                && text.contains("AGENT:\nFake answer to: native between"),
                            "the missed native exchange",
                        ),
                        (
                            !text.contains("external first"),
                            "no repeated external turn",
                        ),
                    ];
                    for (holds, what) in conditions {
                        if !holds {
                            return AssertionOutcome::immediate_failure(format!(
                                "the resumed handover is missing {what}: {text}"
                            ));
                        }
                    }
                    async_assert!(true, "resumed with only the missed turn")
                }),
        )
}

/// An over-budget handover compacts against the fake provider before the adapter starts, and the
/// prompt is sent once.
pub fn test_agent_choice_over_budget_handover_compacts_first() -> Builder {
    let sandbox = AcpSandbox::new();
    let claude_log = sandbox.claude_log();
    let fake = start_fake_model(plain_reply);
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(load_over_budget_conversation())
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(assert_pending_switch(TestHarness::Claude, true))
        .with_step(submit_prompt("prompt after the over-budget handover"))
        .with_step(wait_for_compaction_request(&fake))
        // The summary request must have completed before the adapter is even started.
        .with_step(assert_adapter_log_empty(claude_log.clone()))
        .with_step(wait_for_adapter_prompt(
            claude_log.clone(),
            "prompt after the over-budget handover",
            1,
        ))
        .with_step(
            TestStep::new("Assert the over-budget prompt was sent once").add_named_assertion(
                "one prompt",
                move |_, _| {
                    let sent = prompts(&claude_log.path())
                        .into_iter()
                        .filter(|request| {
                            prompt_text(request).contains("prompt after the over-budget handover")
                        })
                        .count();
                    async_assert!(sent == 1, "expected one prompt, found {sent}")
                },
            ),
        )
}

/// Switching back to ZapNG's own agent keeps its request history append-only: the next request
/// contains the external turns after the earlier history, and the earlier messages are its prefix.
pub fn test_agent_choice_switch_back_keeps_native_prefix() -> Builder {
    let sandbox = AcpSandbox::new();
    let claude_log = sandbox.claude_log();
    let fake = start_fake_model(plain_reply);
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(submit_prompt("before the external turn"))
        .with_step(wait_for_exchange(1))
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("the external turn"))
        .with_step(wait_for_adapter_prompt(claude_log, "the external turn", 1))
        .with_step(wait_for_exchange(2))
        .with_step(wait_for_conversation_text("Hello from the fake ACP agent"))
        .with_step(send_harness_command(TestHarness::ZapNG))
        .with_step(submit_prompt("after the external turn"))
        .with_step(wait_for_provider_request(&fake, "after the external turn"))
        .with_step(assert_selected_provider_request_prefix(&fake))
        .with_step(assert_external_turns_after_the_prefix(&fake))
}

/// Switching away from an external agent ends its process.
pub fn test_agent_choice_switch_ends_previous_run() -> Builder {
    let sandbox = AcpSandbox::new();
    let claude_log = sandbox.claude_log();
    let fake = start_fake_model(plain_reply);
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("keep the external session open"))
        .with_step(wait_for_adapter_prompt(
            claude_log,
            "keep the external session open",
            1,
        ))
        .with_step(wait_for_process_alive(sandbox.clone(), "claude-agent-acp"))
        .with_step(choose_agent_from_footer(TestHarness::ZapNG))
        .with_step(submit_prompt("back to the native agent"))
        .with_step(wait_for_provider_request(&fake, "back to the native agent"))
        .with_step(wait_for_process_exit(sandbox, "claude-agent-acp"))
}

/// A failed start is a notice in the conversation, leaves the conversation on its agent, puts the
/// prompt back in the input, and sends nothing to ZapNG's own agent.
pub fn test_agent_choice_failed_start_restores_prompt() -> Builder {
    let sandbox = AcpSandbox::new();
    let fake = start_fake_model(plain_reply);
    let broken = sandbox.clone();
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(submit_prompt("a normal native turn"))
        .with_step(wait_for_exchange(1))
        .with_step(
            TestStep::new("Make the Claude adapter exit at once").with_action(move |_, _, _| {
                broken.break_claude();
            }),
        )
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("this prompt must come back"))
        // The preflight passed, so the failure below is the adapter's own: the wrapper wrote its
        // marker and exited before the ACP handshake. A failure at the auth preflight would leave
        // no marker and name the preflight in the notice instead.
        .with_step(wait_for_broken_adapter(sandbox.clone()))
        .with_step(wait_for_conversation_text("Could not start Claude Code"))
        .with_step(wait_for_conversation_text("Harness 'claude' setup failed"))
        .with_step(assert_conversation_text_absent(
            "Harness 'claude' auth preflight failed",
        ))
        .with_step(wait_for_input_text("this prompt must come back"))
        .with_step(assert_current_agent(TestHarness::ZapNG))
        .with_step(assert_no_provider_request_contains(
            &fake,
            "this prompt must come back",
        ))
}

/// With no ACP adapter on PATH the fallback notice names the npm package that installs it.
pub fn test_agent_choice_no_adapter_names_npm_package() -> Builder {
    let sandbox = AcpSandbox::without_adapters();
    let fake = start_fake_model(plain_reply);
    harness_builder(sandbox.clone(), &fake)
        .with_step(enter_agent_view())
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("fall back please"))
        .with_step(wait_for_terminal_text(
            "npm install -g @agentclientprotocol/claude-agent-acp",
        ))
        // The preflight passed with the stub CLI; the notice is the missing adapter's fallback,
        // not a preflight failure.
        .with_step(assert_conversation_text_absent(
            "Harness 'claude' auth preflight failed",
        ))
}

/// With any default other than "Ask every time" a new conversation starts on that agent without a
/// picker.
pub fn test_agent_choice_other_defaults_never_ask() -> Builder {
    let mut builder = agent_choice_builder().with_step(
        warp::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab(0),
    );
    for (value, expected) in [
        (AgentHarnessDefault::ZapNG, TestHarness::ZapNG),
        (AgentHarnessDefault::Claude, TestHarness::Claude),
        (AgentHarnessDefault::Codex, TestHarness::Codex),
    ] {
        builder = builder
            .with_step(set_default_agent_value(value))
            .with_step(enter_agent_view())
            .with_step(
                TestStep::new(&format!("Assert the new conversation is on {expected:?}"))
                    .add_named_assertion("the conversation did not ask", move |app, window_id| {
                        let terminal_view_id = terminal_view_id_for_step(app, window_id);
                        let state = state(app, terminal_view_id).expect("conversation state");
                        async_assert!(
                            !state.asking && state.current == Some(expected),
                            "unexpected state: {state:?}"
                        )
                    }),
            )
            .with_step(warp::integration_testing::agent_mode::exit_agent_view());
    }
    builder
}
