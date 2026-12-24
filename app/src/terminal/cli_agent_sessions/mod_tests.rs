use std::fs;
use std::path::Path;
use std::time::Duration;

use input_classifier::InputType;
use tempfile::TempDir;
use warp_core::execution_mode::{AppExecutionMode, ExecutionMode};
use warpui::r#async::Timer;
use warpui::{App, EntityId, ModelContext, ModelHandle};

use super::event::{
    CLIAgentEvent, CLIAgentEventPayload, CLIAgentEventSource, CLIAgentEventType, parse_event,
};
use super::{
    BlockedSource, CLIAgentInputEntrypoint, CLIAgentInputState, CLIAgentSession,
    CLIAgentSessionContext, CLIAgentSessionStatus, CLIAgentSessionsModel, InterruptVerdict,
    TranscriptHost,
};
use crate::ai::blocklist::InputConfig;
use crate::terminal::CLIAgent;

fn cli_agent_session(
    status: CLIAgentSessionStatus,
    received_rich_notification: bool,
) -> CLIAgentSession {
    CLIAgentSession {
        agent: CLIAgent::Claude,
        status,
        session_context: CLIAgentSessionContext::default(),
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        plugin_version: None,
        draft_text: None,
        remote_host: None,
        custom_command_prefix: None,
        received_rich_notification,
    }
}

fn rich_event(event: CLIAgentEventType) -> CLIAgentEvent {
    CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event,
        session_id: Some("abc".to_owned()),
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    }
}

#[test]
fn parse_stop_notification() {
    let body = r#"{"v":1,"agent":"claude","event":"stop","session_id":"abc","cwd":"/tmp/proj","project":"proj","query":"write a haiku","response":"Memory is safe","transcript_path":"/tmp/t.jsonl"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.v, 1);
    assert_eq!(notif.agent, CLIAgent::Claude);
    assert_eq!(notif.event, CLIAgentEventType::Stop);
    assert_eq!(notif.session_id.as_deref(), Some("abc"));
    assert_eq!(notif.cwd.as_deref(), Some("/tmp/proj"));
    assert_eq!(notif.project.as_deref(), Some("proj"));
    assert_eq!(notif.payload.query.as_deref(), Some("write a haiku"));
    assert_eq!(notif.payload.response.as_deref(), Some("Memory is safe"));
    assert_eq!(
        notif.payload.transcript_path.as_deref(),
        Some("/tmp/t.jsonl")
    );
}

#[test]
fn cli_agent_session_context_title_like_text_uses_trimmed_summary() {
    let context = CLIAgentSessionContext {
        summary: Some("  Reviewing changes  ".to_string()),
        query: Some("Latest prompt".to_string()),
        ..Default::default()
    };

    assert_eq!(
        context.title_like_text(),
        Some("Reviewing changes".to_string())
    );
}

#[test]
fn cli_agent_session_context_latest_user_prompt_uses_trimmed_query() {
    let context = CLIAgentSessionContext {
        summary: Some("Reviewing changes".to_string()),
        query: Some("  Latest prompt  ".to_string()),
        ..Default::default()
    };

    assert_eq!(
        context.latest_user_prompt(),
        Some("Latest prompt".to_string())
    );
}

#[test]
fn cli_agent_session_context_title_helpers_ignore_empty_text() {
    let context = CLIAgentSessionContext {
        summary: Some("  ".to_string()),
        query: Some("".to_string()),
        ..Default::default()
    };

    assert_eq!(context.title_like_text(), None);
    assert_eq!(context.latest_user_prompt(), None);
}

#[test]
fn parse_permission_request_notification() {
    let body = r#"{"v":1,"agent":"claude","event":"permission_request","session_id":"abc","cwd":"/tmp/proj","project":"proj","summary":"Wants to run Bash: rm -rf /tmp","tool_name":"Bash","tool_input":{"command":"rm -rf /tmp"}}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.event, CLIAgentEventType::PermissionRequest);
    assert_eq!(
        notif.payload.summary.as_deref(),
        Some("Wants to run Bash: rm -rf /tmp")
    );
    assert_eq!(notif.payload.tool_name.as_deref(), Some("Bash"));
    assert_eq!(
        notif.payload.tool_input_preview.as_deref(),
        Some("rm -rf /tmp")
    );
}

#[test]
fn parse_permission_request_with_file_path() {
    let body = r#"{"v":1,"agent":"claude","event":"permission_request","session_id":"abc","cwd":"/tmp","project":"tmp","tool_name":"Write","tool_input":{"file_path":"/tmp/test.py","content":"print('hi')"}}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(
        notif.payload.tool_input_preview.as_deref(),
        Some("/tmp/test.py")
    );
}

#[test]
fn parse_idle_prompt_notification() {
    let body = r#"{"v":1,"agent":"claude","event":"idle_prompt","session_id":"abc","cwd":"/tmp","project":"tmp","summary":"Claude is waiting for your input"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.event, CLIAgentEventType::IdlePrompt);
    assert_eq!(
        notif.payload.summary.as_deref(),
        Some("Claude is waiting for your input")
    );
}

#[test]
fn parse_agent_needs_input_notification() {
    let body = r#"{"v":1,"agent":"claude","event":"agent_needs_input","session_id":"abc","cwd":"/tmp","project":"tmp","summary":"Some dialog text"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.event, CLIAgentEventType::NeedsInput);
    assert_eq!(notif.payload.summary.as_deref(), Some("Some dialog text"));
}

#[test]
fn parse_session_start_notification() {
    let body = r#"{"v":1,"agent":"claude","event":"session_start","session_id":"abc","cwd":"/tmp","project":"tmp","plugin_version":"1.1.0"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.event, CLIAgentEventType::SessionStart);
    assert_eq!(notif.payload.plugin_version.as_deref(), Some("1.1.0"));
}

#[test]
fn returns_none_for_wrong_sentinel() {
    let body = r#"{"v":1,"agent":"claude","event":"stop"}"#;
    assert!(parse_event(Some("Claude Code"), body).is_none());
}

#[test]
fn returns_none_for_missing_title() {
    let body = r#"{"v":1,"agent":"claude","event":"stop"}"#;
    assert!(parse_event(None, body).is_none());
}

#[test]
fn returns_none_for_invalid_json() {
    assert!(parse_event(Some("warp://cli-agent"), "not json").is_none());
}

#[test]
fn handles_unknown_event_type() {
    let body = r#"{"v":1,"agent":"claude","event":"some_future_event"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();
    assert_eq!(
        notif.event,
        CLIAgentEventType::Unknown("some_future_event".to_string())
    );
}

#[test]
fn handles_missing_optional_fields() {
    let body = r#"{"event":"stop"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.v, 1);
    assert_eq!(notif.agent, CLIAgent::Unknown);
    assert_eq!(notif.event, CLIAgentEventType::Stop);
    assert!(notif.session_id.is_none());
    assert!(notif.cwd.is_none());
    assert!(notif.project.is_none());
    assert!(notif.payload.query.is_none());
}

#[test]
fn handles_special_characters_in_values() {
    let body = r#"{"v":1,"agent":"claude","event":"stop","query":"what does \"hello\" mean?","response":"It means greeting. Use: printf(\"hello\")"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(
        notif.payload.query.as_deref(),
        Some("what does \"hello\" mean?")
    );
    assert_eq!(
        notif.payload.response.as_deref(),
        Some("It means greeting. Use: printf(\"hello\")")
    );
}

#[test]
fn rejects_unsupported_schema_version() {
    let body = r#"{"v":2,"agent":"claude","event":"stop"}"#;
    assert!(parse_event(Some("warp://cli-agent"), body).is_none());
}

#[test]
fn defaults_to_v1_when_version_missing() {
    let body = r#"{"agent":"claude","event":"stop","query":"hi"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();
    assert_eq!(notif.v, 1);
    assert_eq!(notif.payload.query.as_deref(), Some("hi"));
}

#[test]
fn explicit_v1_parses_correctly() {
    let body = r#"{"v":1,"agent":"claude","event":"stop","query":"test"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();
    assert_eq!(notif.v, 1);
    assert_eq!(notif.payload.query.as_deref(), Some("test"));
}

#[test]
fn parse_prompt_submit_notification() {
    let body = r#"{"v":1,"agent":"claude","event":"prompt_submit","session_id":"abc","cwd":"/tmp/proj","project":"proj","query":"fix the bug"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.event, CLIAgentEventType::PromptSubmit);
    assert_eq!(notif.payload.query.as_deref(), Some("fix the bug"));
}

#[test]
fn parse_tool_complete_notification() {
    let body = r#"{"v":1,"agent":"claude","event":"tool_complete","session_id":"abc","cwd":"/tmp/proj","project":"proj","tool_name":"Bash"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.event, CLIAgentEventType::ToolComplete);
    assert_eq!(notif.payload.tool_name.as_deref(), Some("Bash"));
}

#[test]
fn parse_auggie_stop_notification() {
    // Mirrors what the community auggie-warp plugin emits on the Stop hook.
    let body = r#"{"v":1,"agent":"auggie","event":"stop","session_id":"abc","cwd":"/tmp/proj","project":"proj","query":"write a haiku","response":"Memory is safe"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.agent, CLIAgent::Auggie);
    assert_eq!(notif.event, CLIAgentEventType::Stop);
    assert_eq!(notif.payload.query.as_deref(), Some("write a haiku"));
    assert_eq!(notif.payload.response.as_deref(), Some("Memory is safe"));
}

#[test]
fn parse_pi_stop_notification() {
    // Mirrors what the community pi-mono plugin emits on the Stop hook —
    // matches the Auggie shape and uses `"agent":"pi"`, which `resolve_agent`
    // already maps to `CLIAgent::Pi` via `command_prefix()`.
    let body = r#"{"v":1,"agent":"pi","event":"stop","session_id":"abc","cwd":"/tmp/proj","project":"proj","query":"write a haiku","response":"Memory is safe"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.agent, CLIAgent::Pi);
    assert_eq!(notif.event, CLIAgentEventType::Stop);
    assert_eq!(notif.payload.query.as_deref(), Some("write a haiku"));
    assert_eq!(notif.payload.response.as_deref(), Some("Memory is safe"));
}

#[test]
fn parse_droid_stop_notification() {
    // Droid is already a known CLI agent, so structured OSC 777 events using
    // `"agent":"droid"` should resolve through the existing command prefix
    // parser without any Droid-specific parser logic.
    let body = r#"{"v":1,"agent":"droid","event":"stop","session_id":"abc","cwd":"/tmp/proj","project":"proj","query":"write a haiku","response":"Memory is safe"}"#;
    let notif = parse_event(Some("warp://cli-agent"), body).unwrap();

    assert_eq!(notif.agent, CLIAgent::Droid);
    assert_eq!(notif.event, CLIAgentEventType::Stop);
    assert_eq!(notif.payload.query.as_deref(), Some("write a haiku"));
    assert_eq!(notif.payload.response.as_deref(), Some("Memory is safe"));
}

#[test]
fn apply_event_preserves_input_session() {
    let input_state = CLIAgentInputState::Open {
        entrypoint: CLIAgentInputEntrypoint::CtrlG,
        previous_input_config: InputConfig {
            input_type: InputType::Shell,
            is_locked: false,
        },
        previous_was_lock_set_with_empty_buffer: true,
    };
    let mut session = CLIAgentSession {
        agent: CLIAgent::Claude,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext::default(),
        input_state,
        should_auto_toggle_input: false,
        listener: None,
        remote_host: None,
        plugin_version: None,
        draft_text: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event: CLIAgentEventType::PermissionRequest,
        session_id: Some("abc".to_string()),
        cwd: Some("/tmp/proj".to_string()),
        project: Some("proj".to_string()),
        payload: CLIAgentEventPayload {
            summary: Some("Needs approval".to_string()),
            ..Default::default()
        },
    };

    session.apply_event(&event);

    assert_eq!(session.input_state, input_state);
}

#[test]
fn stop_without_query_preserves_previous_prompt() {
    let mut session = CLIAgentSession {
        agent: CLIAgent::DeepSeek,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext {
            query: Some("explain the diff".to_owned()),
            ..Default::default()
        },
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        remote_host: None,
        plugin_version: None,
        draft_text: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::DeepSeek,
        event: CLIAgentEventType::Stop,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload {
            response: Some("deepseek: turn complete".to_owned()),
            ..Default::default()
        },
    };

    session.apply_event(&event);

    assert_eq!(
        session.session_context.query.as_deref(),
        Some("explain the diff")
    );
    assert_eq!(
        session.session_context.response.as_deref(),
        Some("deepseek: turn complete")
    );
}

#[test]
fn is_remote_returns_true_when_remote_host_is_set() {
    let session = CLIAgentSession {
        agent: CLIAgent::Claude,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext::default(),
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        plugin_version: None,
        draft_text: None,
        remote_host: Some("user@devbox".to_owned()),
        custom_command_prefix: None,
        received_rich_notification: false,
    };
    assert!(session.is_remote());
}

#[test]
fn is_remote_returns_false_when_remote_host_is_none() {
    let session = CLIAgentSession {
        agent: CLIAgent::Claude,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext::default(),
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        remote_host: None,
        plugin_version: None,
        draft_text: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };
    assert!(!session.is_remote());
}

#[test]
fn local_failure_is_shared_across_local_sessions() {
    let mut model = CLIAgentSessionsModel::new();

    model.record_plugin_auto_failure(CLIAgent::Claude, None);

    assert!(model.has_plugin_auto_failed(CLIAgent::Claude, &None));
}

#[test]
fn local_failure_does_not_affect_remote_host() {
    let mut model = CLIAgentSessionsModel::new();

    model.record_plugin_auto_failure(CLIAgent::Claude, None);

    let remote = Some("user@devbox".to_owned());
    assert!(!model.has_plugin_auto_failed(CLIAgent::Claude, &remote));
}

#[test]
fn remote_failure_does_not_affect_local() {
    let mut model = CLIAgentSessionsModel::new();

    model.record_plugin_auto_failure(CLIAgent::Claude, Some("user@devbox".to_owned()));

    assert!(!model.has_plugin_auto_failed(CLIAgent::Claude, &None));
}

#[test]
fn remote_failures_are_independent_per_host() {
    let mut model = CLIAgentSessionsModel::new();

    let host_a = Some("user@host-a".to_owned());
    let host_b = Some("user@host-b".to_owned());

    model.record_plugin_auto_failure(CLIAgent::Claude, host_a.clone());

    assert!(model.has_plugin_auto_failed(CLIAgent::Claude, &host_a));
    assert!(!model.has_plugin_auto_failed(CLIAgent::Claude, &host_b));
}

#[test]
fn failure_tracking_is_independent_per_agent() {
    let mut model = CLIAgentSessionsModel::new();

    model.record_plugin_auto_failure(CLIAgent::Claude, None);

    assert!(model.has_plugin_auto_failed(CLIAgent::Claude, &None));
    assert!(!model.has_plugin_auto_failed(CLIAgent::Gemini, &None));
}

#[test]
fn session_start_sets_plugin_version() {
    let mut session = CLIAgentSession {
        agent: CLIAgent::Claude,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext::default(),
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        plugin_version: None,
        draft_text: None,
        remote_host: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event: CLIAgentEventType::SessionStart,
        session_id: Some("abc".to_owned()),
        cwd: Some("/tmp".to_owned()),
        project: Some("proj".to_owned()),
        payload: CLIAgentEventPayload {
            plugin_version: Some("1.5.0".to_owned()),
            ..Default::default()
        },
    };

    session.apply_event(&event);
    assert_eq!(session.plugin_version.as_deref(), Some("1.5.0"));
}

#[test]
fn session_start_without_plugin_version_leaves_none() {
    let mut session = CLIAgentSession {
        agent: CLIAgent::Claude,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext::default(),
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        plugin_version: None,
        draft_text: None,
        remote_host: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event: CLIAgentEventType::SessionStart,
        session_id: Some("abc".to_owned()),
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };

    session.apply_event(&event);
    assert_eq!(session.plugin_version, None);
}

#[test]
fn codex_session_not_rich_until_rich_notification() {
    // Codex's OSC 9 fallback never sets `received_rich_notification`, so the
    // session must not claim rich status even when a fallback listener exists.
    let mut session = CLIAgentSession {
        agent: CLIAgent::Codex,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext::default(),
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        plugin_version: None,
        remote_host: None,
        draft_text: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };
    assert!(!session.supports_rich_status());

    // A structured OSC 777 notification latches the flag -> rich status.
    session.received_rich_notification = true;
    assert!(session.supports_rich_status());
}

#[test]
fn non_codex_session_rich_after_rich_notification() {
    let mut session = CLIAgentSession {
        agent: CLIAgent::Claude,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext::default(),
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        plugin_version: None,
        remote_host: None,
        draft_text: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };
    // No listener and no rich notification yet.
    assert!(!session.supports_rich_status());

    session.received_rich_notification = true;
    assert!(session.supports_rich_status());
}

/// Constructs a session with permission-scoped state already populated, as if
/// a `PermissionRequest` had just been received and the agent is now Blocked.
/// Used by the GH-9525 regression tests below.
fn blocked_claude_session_with_permission_state() -> CLIAgentSession {
    CLIAgentSession {
        agent: CLIAgent::Claude,
        status: CLIAgentSessionStatus::Blocked {
            message: Some("Wants to run bash: rm -rf /tmp".to_owned()),
            source: BlockedSource::PermissionRequest,
        },
        session_context: CLIAgentSessionContext {
            summary: Some("Wants to run bash: rm -rf /tmp".to_owned()),
            tool_name: Some("Bash".to_owned()),
            tool_input_preview: Some("rm -rf /tmp".to_owned()),
            ..Default::default()
        },
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        plugin_version: None,
        draft_text: None,
        remote_host: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    }
}

#[test]
fn stop_clears_permission_scoped_state() {
    // GH-9525: after a PermissionRequest sets `summary`, the Stop event must
    // clear it. Otherwise the tab title falls back to the stale permission
    // text instead of reflecting the now-completed session.
    let mut session = blocked_claude_session_with_permission_state();

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event: CLIAgentEventType::Stop,
        session_id: Some("abc".to_owned()),
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload {
            query: Some("write a haiku".to_owned()),
            response: Some("Memory is safe".to_owned()),
            ..Default::default()
        },
    };

    session.apply_event(&event);

    assert_eq!(session.session_context.summary, None);
    assert_eq!(session.session_context.tool_name, None);
    assert_eq!(session.session_context.tool_input_preview, None);
    assert_eq!(
        session.session_context.query.as_deref(),
        Some("write a haiku"),
    );
    assert_eq!(
        session.session_context.response.as_deref(),
        Some("Memory is safe"),
    );
    assert!(matches!(session.status, CLIAgentSessionStatus::Success));
}

#[test]
fn permission_replied_clears_permission_scoped_state() {
    // When the user replies to a permission prompt the agent transitions back
    // to InProgress; the now-stale summary/tool fields must be cleared so they
    // don't leak into UI surfaces during the next turn.
    let mut session = blocked_claude_session_with_permission_state();

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event: CLIAgentEventType::PermissionReplied,
        session_id: Some("abc".to_owned()),
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };

    session.apply_event(&event);

    assert_eq!(session.session_context.summary, None);
    assert_eq!(session.session_context.tool_name, None);
    assert_eq!(session.session_context.tool_input_preview, None);
    assert!(matches!(session.status, CLIAgentSessionStatus::InProgress));
}

#[test]
fn prompt_submit_clears_permission_scoped_state() {
    // PromptSubmit already clears `response`; clearing the permission-scoped
    // fields keeps the same hygiene if the user manages to start a new turn
    // while permission state is still populated (e.g. an abandoned permission
    // flow that was not closed by an explicit PermissionReplied).
    let mut session = blocked_claude_session_with_permission_state();
    session.session_context.response = Some("stale response".to_owned());

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event: CLIAgentEventType::PromptSubmit,
        session_id: Some("abc".to_owned()),
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload {
            query: Some("next prompt".to_owned()),
            ..Default::default()
        },
    };

    session.apply_event(&event);

    assert_eq!(session.session_context.summary, None);
    assert_eq!(session.session_context.tool_name, None);
    assert_eq!(session.session_context.tool_input_preview, None);
    assert_eq!(session.session_context.response, None);
    assert_eq!(
        session.session_context.query.as_deref(),
        Some("next prompt")
    );
    assert!(matches!(session.status, CLIAgentSessionStatus::InProgress));
}

#[test]
fn tool_complete_clears_permission_scoped_state() {
    // GH-11082: answering an AskUserQuestion emits only ToolComplete (the
    // plugin sends no PermissionReplied for it), so the Blocked -> InProgress
    // transition here must also clear the stale summary. Otherwise the tab
    // title keeps showing "Wants to run AskUserQuestion: ..." until the next
    // prompt or Stop.
    let mut session = blocked_claude_session_with_permission_state();

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event: CLIAgentEventType::ToolComplete,
        session_id: Some("abc".to_owned()),
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };

    session.apply_event(&event);

    assert_eq!(session.session_context.summary, None);
    assert_eq!(session.session_context.tool_name, None);
    assert_eq!(session.session_context.tool_input_preview, None);
    assert!(matches!(session.status, CLIAgentSessionStatus::InProgress));
}

#[test]
fn permission_request_still_populates_summary_and_tool_fields() {
    // Sanity: clearing permission-scoped state on Stop/Reply/Submit must not
    // also break the PermissionRequest path that initially populates them.
    let mut session = CLIAgentSession {
        agent: CLIAgent::Claude,
        status: CLIAgentSessionStatus::InProgress,
        session_context: CLIAgentSessionContext::default(),
        input_state: CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        plugin_version: None,
        draft_text: None,
        remote_host: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };

    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Claude,
        event: CLIAgentEventType::PermissionRequest,
        session_id: Some("abc".to_owned()),
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload {
            summary: Some("Wants to run bash: rm -rf /tmp".to_owned()),
            tool_name: Some("Bash".to_owned()),
            tool_input_preview: Some("rm -rf /tmp".to_owned()),
            ..Default::default()
        },
    };

    session.apply_event(&event);

    assert_eq!(
        session.session_context.summary.as_deref(),
        Some("Wants to run bash: rm -rf /tmp"),
    );
    assert_eq!(session.session_context.tool_name.as_deref(), Some("Bash"));
    assert_eq!(
        session.session_context.tool_input_preview.as_deref(),
        Some("rm -rf /tmp"),
    );
    assert!(matches!(
        session.status,
        CLIAgentSessionStatus::Blocked { .. },
    ));
}

#[test]
fn needs_input_blocks_session_with_the_event_summary() {
    let mut session = cli_agent_session(CLIAgentSessionStatus::InProgress, true);

    let event = CLIAgentEvent {
        payload: CLIAgentEventPayload {
            summary: Some("Some dialog text".to_owned()),
            ..Default::default()
        },
        ..rich_event(CLIAgentEventType::NeedsInput)
    };

    let new_status = session.apply_event(&event);

    let expected = CLIAgentSessionStatus::Blocked {
        message: Some("Some dialog text".to_owned()),
        source: BlockedSource::NeedsInput,
    };
    assert_eq!(new_status, Some(expected.clone()));
    assert_eq!(session.status, expected);
    assert!(session.is_blocked_on_needs_input());
}

#[test]
fn needs_input_without_a_summary_blocks_session_with_the_generic_message() {
    let mut session = cli_agent_session(CLIAgentSessionStatus::InProgress, true);

    let new_status = session.apply_event(&rich_event(CLIAgentEventType::NeedsInput));

    let expected = CLIAgentSessionStatus::Blocked {
        message: Some("Agent requires user input".to_owned()),
        source: BlockedSource::NeedsInput,
    };
    assert_eq!(new_status, Some(expected));
    assert!(session.is_blocked_on_needs_input());
}

#[test]
fn blocked_status_records_the_event_that_caused_it() {
    for (event, expected_source) in [
        (
            CLIAgentEventType::PermissionRequest,
            BlockedSource::PermissionRequest,
        ),
        (
            CLIAgentEventType::QuestionAsked,
            BlockedSource::QuestionAsked,
        ),
        (CLIAgentEventType::NeedsInput, BlockedSource::NeedsInput),
    ] {
        let mut session = cli_agent_session(CLIAgentSessionStatus::InProgress, true);

        session.apply_event(&rich_event(event));

        let CLIAgentSessionStatus::Blocked { source, .. } = session.status else {
            panic!("expected a blocked status");
        };
        assert_eq!(source, expected_source);
        assert_eq!(
            session.is_blocked_on_needs_input(),
            expected_source == BlockedSource::NeedsInput
        );
    }
}

#[test]
fn permission_request_after_needs_input_is_no_longer_blocked_on_needs_input() {
    let mut session = cli_agent_session(CLIAgentSessionStatus::InProgress, true);
    session.apply_event(&rich_event(CLIAgentEventType::NeedsInput));

    session.apply_event(&rich_event(CLIAgentEventType::PermissionRequest));

    assert!(!session.is_blocked_on_needs_input());
}

#[test]
fn tool_complete_after_needs_input_returns_session_to_in_progress() {
    let mut session = cli_agent_session(CLIAgentSessionStatus::InProgress, true);
    session.apply_event(&rich_event(CLIAgentEventType::NeedsInput));

    session.apply_event(&rich_event(CLIAgentEventType::ToolComplete));

    assert_eq!(session.status, CLIAgentSessionStatus::InProgress);
    assert!(!session.is_blocked_on_needs_input());
}

#[test]
fn idle_prompt_after_needs_input_keeps_session_blocked() {
    let mut session = cli_agent_session(CLIAgentSessionStatus::InProgress, true);
    session.apply_event(&rich_event(CLIAgentEventType::NeedsInput));

    let new_status = session.apply_event(&rich_event(CLIAgentEventType::IdlePrompt));

    assert_eq!(new_status, None);
    assert!(matches!(
        session.status,
        CLIAgentSessionStatus::Blocked { .. }
    ));
    assert!(session.is_blocked_on_needs_input());
}

fn assert_needs_input_blocks_session_in_mode(mode: ExecutionMode, expect_blocked: bool) {
    App::test((), |mut app| async move {
        app.add_singleton_model(|ctx| AppExecutionMode::new(mode, false, ctx));
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });

        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::NeedsInput), ctx);
        });

        let status = model.read(&app, |m, _| m.session(view_id).map(|s| s.status.clone()));
        assert_eq!(
            matches!(status, Some(CLIAgentSessionStatus::Blocked { .. })),
            expect_blocked
        );
    });
}

#[test]
fn needs_input_blocks_autonomous_sessions() {
    assert_needs_input_blocks_session_in_mode(ExecutionMode::Sdk, true);
}

#[test]
fn needs_input_is_ignored_in_the_desktop_app() {
    assert_needs_input_blocks_session_in_mode(ExecutionMode::App, false);
}

#[test]
fn stop_with_pending_background_work_keeps_session_in_progress() {
    let body = r#"{"v":1,"agent":"claude","event":"stop","query":"build it","response":"Build started in the background.","background_task_count":1,"session_cron_count":2}"#;
    let event = parse_event(Some("warp://cli-agent"), body).unwrap();
    assert_eq!(event.payload.pending_background_work_count, Some(3));
    assert!(event.payload.has_pending_background_work());
    let mut session = cli_agent_session(CLIAgentSessionStatus::InProgress, true);

    assert_eq!(session.apply_event(&event), None);

    assert_eq!(session.status, CLIAgentSessionStatus::InProgress);
    assert_eq!(
        session.session_context.response.as_deref(),
        Some("Build started in the background.")
    );
}

#[test]
fn stop_without_pending_background_work_succeeds() {
    let body = r#"{"v":1,"agent":"claude","event":"stop","background_task_count":0,"session_cron_count":0}"#;
    let event = parse_event(Some("warp://cli-agent"), body).unwrap();
    let mut session = cli_agent_session(CLIAgentSessionStatus::InProgress, true);

    assert_eq!(
        session.apply_event(&event),
        Some(CLIAgentSessionStatus::Success)
    );
}

fn plugin_event(agent: CLIAgent, event: CLIAgentEventType, version: Option<&str>) -> CLIAgentEvent {
    CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent,
        event,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload {
            plugin_version: version.map(str::to_owned),
            ..Default::default()
        },
    }
}

#[test]
fn listener_registered_mid_session_assumes_the_minimum_plugin_version() {
    let stop = plugin_event(CLIAgent::Claude, CLIAgentEventType::Stop, None);
    assert_eq!(
        CLIAgentSessionsModel::plugin_version_for_registration(&stop, Some("2.0.0")).as_deref(),
        Some("2.0.0")
    );
}

#[test]
fn session_start_reports_the_plugin_version_as_it_is() {
    let old = plugin_event(CLIAgent::Claude, CLIAgentEventType::SessionStart, None);
    assert_eq!(
        CLIAgentSessionsModel::plugin_version_for_registration(&old, Some("2.0.0")),
        None
    );
    let current = plugin_event(
        CLIAgent::Claude,
        CLIAgentEventType::SessionStart,
        Some("1.1.0"),
    );
    assert_eq!(
        CLIAgentSessionsModel::plugin_version_for_registration(&current, Some("2.0.0")).as_deref(),
        Some("1.1.0")
    );
}

#[test]
fn codex_registered_mid_session_keeps_no_plugin_version() {
    let stop = plugin_event(CLIAgent::Codex, CLIAgentEventType::Stop, None);
    assert_eq!(
        CLIAgentSessionsModel::plugin_version_for_registration(&stop, Some("2.0.0")),
        None
    );
}

// --- Ctrl-C pending-cancel state machine ---

/// Grace window used by the tests below. Long enough to comfortably
/// distinguish "fired at the original deadline" from "reset" under CI
/// scheduling jitter, short enough to keep the suite fast.
const TEST_WINDOW: Duration = Duration::from_millis(200);
/// Extra margin added when waiting for `TEST_WINDOW` to lapse.
const TEST_WINDOW_BUFFER: Duration = Duration::from_millis(150);

impl CLIAgentSessionsModel {
    /// Observes a Ctrl-C typed where no transcript can be read.
    fn observe_ctrl_c_write_with_window(
        &mut self,
        view_id: EntityId,
        window: Duration,
        ctx: &mut ModelContext<Self>,
    ) {
        self.observe_user_pty_write_with_window(view_id, b"\x03", None, window, ctx);
    }
}

#[test]
fn ctrl_c_does_not_arm_on_optimistic_in_progress_before_prompt_submit() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });

        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });

        assert!(
            !model.read(&app, |m, _| m
                .has_pending_or_resolved_ctrl_c_cancel(view_id)),
            "must not arm on the optimistic InProgress set at registration, before any turn started"
        );
    });
}

#[test]
fn ctrl_c_arms_when_in_progress_rich_and_prompt_submitted() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });

        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });

        assert!(model.read(&app, |m, _| {
            m.has_pending_or_resolved_ctrl_c_cancel(view_id)
        }));
    });
}

#[test]
fn ctrl_c_arms_when_blocked_rich_and_prompt_submitted() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(
                view_id,
                &rich_event(CLIAgentEventType::PermissionRequest),
                ctx,
            );
        });

        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });

        assert!(model.read(&app, |m, _| {
            m.has_pending_or_resolved_ctrl_c_cancel(view_id)
        }));
    });
}

#[test]
fn ctrl_c_does_not_arm_when_status_is_success() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::Stop), ctx);
        });

        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });

        assert!(!model.read(&app, |m, _| {
            m.has_pending_or_resolved_ctrl_c_cancel(view_id)
        }));
    });
}

#[test]
fn ctrl_c_does_not_arm_for_codex_osc9_fallback_session() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, false),
                ctx,
            );
        });
        // Codex's OSC 9 fallback never latches `received_rich_notification`,
        // even though `has_seen_prompt_submit` is still tracked.
        model.update(&mut app, |m, ctx| {
            m.update_from_event(
                view_id,
                &CLIAgentEvent {
                    source: CLIAgentEventSource::CodexOsc9Fallback,
                    ..rich_event(CLIAgentEventType::PromptSubmit)
                },
                ctx,
            );
        });

        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });

        assert!(
            !model.read(&app, |m, _| m
                .has_pending_or_resolved_ctrl_c_cancel(view_id)),
            "a Codex OSC 9 fallback session must never arm the Ctrl-C cancel window"
        );
    });
}

#[test]
fn window_lapse_transitions_session_to_cancelled() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });

        Timer::after(TEST_WINDOW + TEST_WINDOW_BUFFER).await;

        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Cancelled)
            );
            assert!(m.has_pending_or_resolved_ctrl_c_cancel(view_id));
        });
    });
}

/// Arms a window for an InProgress+rich session that has seen `prompt_submit`,
/// then applies `disarming_event` immediately and asserts the window no
/// longer resolves to `Cancelled` once it would have lapsed.
fn assert_event_disarms_pending_cancel(disarming_event: CLIAgentEvent) {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });
        assert!(model.read(&app, |m, _| {
            m.has_pending_or_resolved_ctrl_c_cancel(view_id)
        }));

        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &disarming_event, ctx);
        });
        assert!(!model.read(&app, |m, _| {
            m.has_pending_or_resolved_ctrl_c_cancel(view_id)
        }));

        Timer::after(TEST_WINDOW + TEST_WINDOW_BUFFER).await;

        model.read(&app, |m, _| {
            assert_ne!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Cancelled),
                "a disarming event must prevent the lapsed window from cancelling the session"
            );
        });
    });
}

#[test]
fn stop_event_disarms_pending_cancel() {
    assert_event_disarms_pending_cancel(rich_event(CLIAgentEventType::Stop));
}

#[test]
fn stop_failure_event_disarms_pending_cancel() {
    assert_event_disarms_pending_cancel(rich_event(CLIAgentEventType::StopFailure));
}

#[test]
fn permission_request_event_disarms_pending_cancel() {
    assert_event_disarms_pending_cancel(rich_event(CLIAgentEventType::PermissionRequest));
}

#[test]
fn question_asked_event_disarms_pending_cancel() {
    assert_event_disarms_pending_cancel(rich_event(CLIAgentEventType::QuestionAsked));
}

#[test]
fn prompt_submit_event_disarms_pending_cancel() {
    assert_event_disarms_pending_cancel(rich_event(CLIAgentEventType::PromptSubmit));
}

#[test]
fn tool_complete_does_not_disarm_pending_cancel() {
    // A tool that was already running when the user interrupted still
    // reports `tool_complete` afterwards, so unlike other plugin events it
    // says nothing about whether the turn goes on. If it disarmed the
    // window, or moved a `Blocked` session back to `InProgress`, the
    // interrupted session would stay stuck as running.
    App::test((), |mut app| async move {
        app.add_singleton_model(|ctx| AppExecutionMode::new(ExecutionMode::Sdk, false, ctx));
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
            m.update_from_event(
                view_id,
                &rich_event(CLIAgentEventType::PermissionRequest),
                ctx,
            );
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::ToolComplete), ctx);
        });
        model.read(&app, |m, _| {
            assert!(
                matches!(
                    m.session(view_id).map(|s| &s.status),
                    Some(CLIAgentSessionStatus::Blocked { .. })
                ),
                "a ToolComplete inside the window must not change the status"
            );
        });

        Timer::after(TEST_WINDOW + TEST_WINDOW_BUFFER).await;

        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Cancelled),
                "a ToolComplete must not disarm the pending-cancel window"
            );
        });

        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::ToolComplete), ctx);
        });
        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Cancelled),
                "a ToolComplete after the window lapsed must not resume the session"
            );
        });

        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::InProgress)
            );
        });
    });
}

#[test]
fn idle_prompt_does_not_disarm_pending_cancel() {
    // Unlike other plugin events, `IdlePrompt` means the CLI is sitting
    // idle at its interactive prompt -- evidence of idleness, not
    // aliveness. If it disarmed the window, an idle notification arriving
    // instead of a genuine `stop`/`stop_failure` after an interrupt would
    // leave the session stuck exactly like the bug this feature exists to
    // fix, so the window must survive it and still resolve to `Cancelled`
    // once it lapses.
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });
        assert!(model.read(&app, |m, _| {
            m.has_pending_or_resolved_ctrl_c_cancel(view_id)
        }));

        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::IdlePrompt), ctx);
        });
        assert!(
            model.read(&app, |m, _| {
                m.has_pending_or_resolved_ctrl_c_cancel(view_id)
            }),
            "an IdlePrompt must not disarm the pending-cancel window"
        );

        Timer::after(TEST_WINDOW + TEST_WINDOW_BUFFER).await;

        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Cancelled),
                "an IdlePrompt must not prevent the lapsed window from cancelling the session"
            );
        });
    });
}

#[test]
fn late_stop_after_cancelled_flips_status_to_success() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });
        Timer::after(TEST_WINDOW + TEST_WINDOW_BUFFER).await;
        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Cancelled)
            );
        });

        // A `stop` hook that arrives after the window already marked the
        // session Cancelled must still flow through and flip to Success.
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::Stop), ctx);
        });

        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Success)
            );
        });
    });
}

#[test]
fn prompt_submit_after_cancelled_returns_session_to_in_progress() {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });
        Timer::after(TEST_WINDOW + TEST_WINDOW_BUFFER).await;
        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Cancelled)
            );
        });

        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });

        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::InProgress)
            );
        });
    });
}

#[test]
fn stale_timer_callback_after_disarming_event_does_not_overwrite_newer_status() {
    // WarpUI's `SpawnedFutureHandle::abort` only takes effect the next time
    // the future is polled: if the timer already completed and queued its
    // resolve callback before a disarming event arrives, that callback can
    // still run after `abort()` was called on it. The token guard in
    // `resolve_pending_cancel` must make the stale callback a no-op instead
    // of overwriting the disarming event's status.
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });
        let armed_token = model
            .read(&app, |m, _| {
                m.ctrl_c_cancel_state
                    .get(&view_id)
                    .and_then(|s| s.pending_cancel.as_ref())
                    .map(|pending| pending.token)
            })
            .expect("window should be armed");

        // A disarming event arrives before the queued callback runs.
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::Stop), ctx);
        });
        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Success)
            );
        });

        // The stale callback finally runs with the pre-disarm token. It must
        // be a no-op: the disarming event's Success status must survive.
        model.update(&mut app, |m, ctx| {
            m.resolve_pending_cancel(view_id, armed_token, InterruptVerdict::Interrupted, ctx);
        });

        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Success),
                "a stale timer callback must not overwrite a newer disarming event's status"
            );
        });
    });
}

#[test]
fn remove_session_clears_pending_cancel_state() {
    // The model is a process-lifetime singleton, so a closed session that
    // saw a `prompt_submit` (and possibly armed a window) must not leave an
    // orphaned `ctrl_c_cancel_state` entry behind.
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, TEST_WINDOW, ctx);
        });
        assert!(model.read(&app, |m, _| m.ctrl_c_cancel_state.contains_key(&view_id)));

        model.update(&mut app, |m, ctx| {
            m.remove_session(view_id, ctx);
        });

        assert!(
            model.read(&app, |m, _| !m.ctrl_c_cancel_state.contains_key(&view_id)),
            "remove_session must clear the ctrl_c_cancel_state entry for the closed session"
        );
    });
}

#[test]
fn second_ctrl_c_while_armed_reuses_the_existing_window() {
    // Deliberately larger/looser than `TEST_WINDOW` so the checkpoint below
    // has a wide, unambiguous margin on both sides: comfortably after the
    // original deadline, and comfortably before what a reset (rather than
    // reused) window would require.
    let window = Duration::from_millis(300);
    let before_deadline = Duration::from_millis(250);
    let checkpoint_after_second_ctrl_c = Duration::from_millis(100);

    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        model.update(&mut app, |m, ctx| {
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
        });
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, window, ctx);
        });

        // Second Ctrl-C at t=250ms, shortly before the original t=300ms
        // deadline. Check at t=350ms: 50ms past the original deadline, but
        // 200ms short of a reset deadline (250+300=550ms) — reuse and reset
        // are unambiguous at this checkpoint.
        Timer::after(before_deadline).await;
        model.update(&mut app, |m, ctx| {
            m.observe_ctrl_c_write_with_window(view_id, window, ctx);
        });
        Timer::after(checkpoint_after_second_ctrl_c).await;

        model.read(&app, |m, _| {
            assert_eq!(
                m.session(view_id).map(|s| &s.status),
                Some(&CLIAgentSessionStatus::Cancelled),
                "a second Ctrl-C while armed must reuse the existing window, not reset it"
            );
        });
    });
}

/// Registers an InProgress+rich session of `agent` that has seen
/// `prompt_submit`, and returns whether writing `bytes` to its PTY as user
/// input arms the pending-cancel window.
fn arms_on_user_write(agent: CLIAgent, bytes: &'static [u8]) -> bool {
    App::test((), |mut app| async move {
        let model = app.add_singleton_model(|_| CLIAgentSessionsModel::new());
        let view_id = EntityId::new();
        model.update(&mut app, |m, ctx| {
            m.set_session(
                view_id,
                CLIAgentSession {
                    agent,
                    ..cli_agent_session(CLIAgentSessionStatus::InProgress, true)
                },
                ctx,
            );
            m.update_from_event(view_id, &rich_event(CLIAgentEventType::PromptSubmit), ctx);
            m.observe_user_pty_write_with_window(view_id, bytes, None, TEST_WINDOW, ctx);
        });
        model.read(&app, |m, _| {
            m.has_pending_or_resolved_ctrl_c_cancel(view_id)
        })
    })
}

#[test]
fn ctrl_c_arms_pending_cancel_only_as_a_lone_byte() {
    assert!(arms_on_user_write(CLIAgent::Claude, b"\x03"));
    assert!(arms_on_user_write(CLIAgent::Codex, b"\x03"));
    // Pasted or typed-ahead input that merely contains the byte is not the
    // user pressing Ctrl-C.
    assert!(!arms_on_user_write(CLIAgent::Claude, b"a\x03"));
    assert!(!arms_on_user_write(CLIAgent::Claude, b"q"));
}

#[test]
fn escape_arms_pending_cancel_for_codex_only() {
    // Codex interrupts its turn on Escape; the Kitty keyboard protocol,
    // which Codex enables, encodes the key as CSI 27 u.
    assert!(arms_on_user_write(CLIAgent::Codex, b"\x1b"));
    assert!(arms_on_user_write(CLIAgent::Codex, b"\x1b[27u"));
    // An arrow key starts with the Escape byte but is not the Escape key.
    assert!(!arms_on_user_write(CLIAgent::Codex, b"\x1b[A"));
    // In other agents Escape may only dismiss a menu, so without a transcript
    // that tells, nothing is concluded from it.
    assert!(!arms_on_user_write(CLIAgent::Claude, b"\x1b"));
    assert!(!arms_on_user_write(CLIAgent::Claude, b"\x1b[27u"));
}

const TRANSCRIPT_SESSION_ID: &str = "11111111-2222-4333-8444-555555555555";
const CLAUDE_PROMPT: &str = r#"{"type":"user","message":{"role":"user","content":"count"}}"#;
const CLAUDE_ANSWER: &str =
    r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"1"}]}}"#;
const CLAUDE_INTERRUPTION: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;

/// A working Claude Code session whose files are in a directory of the test's own.
struct SessionWithTranscript {
    model: ModelHandle<CLIAgentSessionsModel>,
    view_id: EntityId,
    claude_home: TempDir,
}

impl SessionWithTranscript {
    fn new(app: &mut App, transcript: &[&str]) -> Self {
        app.add_singleton_model(|ctx| AppExecutionMode::new(ExecutionMode::Sdk, false, ctx));
        let session = Self {
            model: app.add_singleton_model(|_| CLIAgentSessionsModel::new()),
            view_id: EntityId::new(),
            claude_home: TempDir::new().expect("temporary directory"),
        };
        for directory in ["projects/-work", "sessions"] {
            fs::create_dir_all(session.claude_home.path().join(directory)).unwrap();
        }
        session.write_transcript(transcript);

        let view_id = session.view_id;
        session.model.update(app, |m, ctx| {
            m.set_session(
                view_id,
                cli_agent_session(CLIAgentSessionStatus::InProgress, true),
                ctx,
            );
        });
        // The end of an earlier turn tells where the agent keeps its files.
        let mut stop = session.event(CLIAgentEventType::Stop);
        stop.payload.transcript_path = Some(session.transcript_path().to_str().unwrap().to_owned());
        session.apply(app, stop);
        session.apply(app, session.event(CLIAgentEventType::PromptSubmit));
        session
    }

    fn transcript_path(&self) -> std::path::PathBuf {
        self.claude_home
            .path()
            .join(format!("projects/-work/{TRANSCRIPT_SESSION_ID}.jsonl"))
    }

    fn write_transcript(&self, lines: &[&str]) {
        write_lines(&self.transcript_path(), lines);
    }

    fn write_activity(&self, status: &str) {
        fs::write(
            self.claude_home.path().join("sessions/1.json"),
            format!(
                r#"{{"sessionId":"{TRANSCRIPT_SESSION_ID}","status":"{status}","updatedAt":1}}"#
            ),
        )
        .unwrap();
    }

    fn event(&self, event: CLIAgentEventType) -> CLIAgentEvent {
        CLIAgentEvent {
            session_id: Some(TRANSCRIPT_SESSION_ID.to_owned()),
            ..rich_event(event)
        }
    }

    fn apply(&self, app: &mut App, event: CLIAgentEvent) {
        self.model
            .update(app, |m, ctx| m.update_from_event(self.view_id, &event, ctx));
    }

    fn press(&self, app: &mut App, bytes: &[u8]) {
        self.model.update(app, |m, ctx| {
            m.observe_user_pty_write_with_window(
                self.view_id,
                bytes,
                Some(TranscriptHost::Local),
                TEST_WINDOW,
                ctx,
            );
        });
    }

    fn status(&self, app: &App) -> CLIAgentSessionStatus {
        self.model
            .read(app, |m, _| m.session(self.view_id).unwrap().status.clone())
    }

    fn is_checking(&self, app: &App) -> bool {
        self.model.read(app, |m, _| {
            m.ctrl_c_cancel_state[&self.view_id]
                .pending_cancel
                .is_some()
        })
    }
}

fn write_lines(path: &Path, lines: &[&str]) {
    fs::write(
        path,
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>(),
    )
    .unwrap();
}

/// Waits until the first check of a keypress is over.
async fn first_check() {
    Timer::after(TEST_WINDOW + TEST_WINDOW_BUFFER).await;
}

/// Waits, after `first_check`, until the last check of a keypress is over.
async fn remaining_checks() {
    Timer::after(TEST_WINDOW * 7 + TEST_WINDOW_BUFFER).await;
}

#[test]
fn interruption_in_transcript_cancels_session() {
    for key in [b"\x03".as_slice(), b"\x1b", b"\x1b[27u"] {
        App::test((), |mut app| async move {
            let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
            session.press(&mut app, key);
            session.write_transcript(&[CLAUDE_PROMPT, CLAUDE_ANSWER, CLAUDE_INTERRUPTION]);
            assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);

            first_check().await;
            assert_eq!(session.status(&app), CLIAgentSessionStatus::Cancelled);
            assert!(!session.is_checking(&app));
        });
    }
}

#[test]
fn keypress_that_interrupts_nothing_leaves_session_in_progress() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
        session.write_activity("busy");
        session.press(&mut app, b"\x03");

        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);
        remaining_checks().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);
        assert!(
            !session.is_checking(&app),
            "nothing may be read once the checks of a keypress are over"
        );
    });
}

#[test]
fn interruption_recorded_late_cancels_session() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
        session.press(&mut app, b"\x03");
        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);

        session.write_transcript(&[CLAUDE_PROMPT, CLAUDE_ANSWER, CLAUDE_INTERRUPTION]);
        remaining_checks().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::Cancelled);
    });
}

#[test]
fn earlier_interruption_does_not_cancel_the_turn_after_it() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(
            &mut app,
            &[
                CLAUDE_PROMPT,
                CLAUDE_ANSWER,
                CLAUDE_INTERRUPTION,
                CLAUDE_PROMPT,
                CLAUDE_ANSWER,
            ],
        );
        session.press(&mut app, b"\x03");
        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);
    });
}

#[test]
fn prompt_taken_back_by_ctrl_c_cancels_session() {
    // Claude Code records nothing when it is interrupted before its answer
    // starts, and only its process says that the turn is over.
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT]);
        session.write_activity("idle");
        session.press(&mut app, b"\x1b");
        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::Cancelled);
    });
}

#[test]
fn unreadable_transcript_leaves_ctrl_c_to_the_guess() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[]);
        fs::remove_file(session.transcript_path()).unwrap();

        session.press(&mut app, b"\x1b");
        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);

        session.press(&mut app, b"\x03");
        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::Cancelled);
    });
}

#[test]
fn second_keypress_during_the_checks_is_checked_too() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
        session.press(&mut app, b"\x03");
        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);

        session.press(&mut app, b"\x03");
        session.write_transcript(&[CLAUDE_PROMPT, CLAUDE_ANSWER, CLAUDE_INTERRUPTION]);
        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::Cancelled);
    });
}

#[test]
fn second_keypress_in_the_window_is_checked_too() {
    // The first check comes too soon after the second keypress to see what
    // it did; the checks after it must.
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
        session.press(&mut app, b"\x03");
        session.press(&mut app, b"\x03");
        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);

        session.write_transcript(&[CLAUDE_PROMPT, CLAUDE_ANSWER, CLAUDE_INTERRUPTION]);
        remaining_checks().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::Cancelled);
    });
}

#[test]
fn tool_complete_in_the_window_counts_once_the_turn_goes_on() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
        session.write_activity("busy");
        session.apply(
            &mut app,
            session.event(CLIAgentEventType::PermissionRequest),
        );
        session.press(&mut app, b"\x03");
        session.apply(&mut app, session.event(CLIAgentEventType::ToolComplete));
        assert!(matches!(
            session.status(&app),
            CLIAgentSessionStatus::Blocked { .. }
        ));

        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);
    });
}

#[test]
fn event_sent_before_the_interruption_does_not_hide_it() {
    // The hooks take a moment, so an event can arrive after the keypress that
    // ended the turn it is about.
    for event in [
        CLIAgentEventType::PermissionRequest,
        CLIAgentEventType::PromptSubmit,
    ] {
        App::test((), |mut app| async move {
            let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
            session.press(&mut app, b"\x03");
            session.write_transcript(&[CLAUDE_PROMPT, CLAUDE_ANSWER, CLAUDE_INTERRUPTION]);
            session.apply(&mut app, session.event(event));

            first_check().await;
            assert_eq!(session.status(&app), CLIAgentSessionStatus::Cancelled);
        });
    }
}

#[test]
fn prompt_after_an_interruption_keeps_session_in_progress() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
        session.press(&mut app, b"\x03");
        session.write_transcript(&[
            CLAUDE_PROMPT,
            CLAUDE_ANSWER,
            CLAUDE_INTERRUPTION,
            CLAUDE_PROMPT,
        ]);
        session.write_activity("busy");
        session.apply(&mut app, session.event(CLIAgentEventType::PromptSubmit));

        first_check().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::InProgress);
    });
}

#[test]
fn session_that_ends_during_the_checks_stays_ended() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
        session.press(&mut app, b"\x03");
        session.write_transcript(&[CLAUDE_PROMPT, CLAUDE_ANSWER, CLAUDE_INTERRUPTION]);
        session.model.update(&mut app, |m, ctx| {
            m.remove_session(session.view_id, ctx);
        });

        first_check().await;
        session.model.read(&app, |m, _| {
            assert!(m.session(session.view_id).is_none());
            assert!(!m.ctrl_c_cancel_state.contains_key(&session.view_id));
        });
    });
}

#[test]
fn turn_that_ends_during_the_checks_keeps_its_status() {
    App::test((), |mut app| async move {
        let session = SessionWithTranscript::new(&mut app, &[CLAUDE_PROMPT, CLAUDE_ANSWER]);
        session.press(&mut app, b"\x03");
        first_check().await;
        session.apply(&mut app, session.event(CLIAgentEventType::Stop));
        session.write_activity("idle");

        remaining_checks().await;
        assert_eq!(session.status(&app), CLIAgentSessionStatus::Success);
    });
}
