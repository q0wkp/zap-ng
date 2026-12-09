// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use warp_core::cli_agent_protocol::CLI_AGENT_NOTIFICATION_SENTINEL;

use super::*;
use crate::terminal::cli_agent_sessions::CLIAgentSession;
use crate::terminal::cli_agent_sessions::event::{CLIAgentEventSource, CLIAgentEventType};

#[test]
fn codex_parses_any_text_as_stop() {
    let event = Osc9FallbackSessionHandler::parse_osc9_text(CLIAgent::Codex, "Agent turn complete")
        .unwrap();
    assert_eq!(event.event, CLIAgentEventType::Stop);
    assert_eq!(event.agent, CLIAgent::Codex);
    assert_eq!(event.payload.query.as_deref(), Some("Agent turn complete"));
}

#[test]
fn codex_body_becomes_query() {
    let event = Osc9FallbackSessionHandler::parse_osc9_text(
        CLIAgent::Codex,
        "I've updated the README with the new instructions.",
    )
    .unwrap();
    assert_eq!(event.event, CLIAgentEventType::Stop);
    assert_eq!(
        event.payload.query.as_deref(),
        Some("I've updated the README with the new instructions.")
    );
}

#[test]
fn codex_approval_text_still_becomes_stop() {
    let event = Osc9FallbackSessionHandler::parse_osc9_text(
        CLIAgent::Codex,
        "Approval requested: rm -rf /tmp/foo",
    )
    .unwrap();
    assert_eq!(event.event, CLIAgentEventType::Stop);
    assert_eq!(
        event.payload.query.as_deref(),
        Some("Approval requested: rm -rf /tmp/foo")
    );
}

#[test]
fn codex_ignores_empty_body() {
    assert!(Osc9FallbackSessionHandler::parse_osc9_text(CLIAgent::Codex, "").is_none());
    assert!(Osc9FallbackSessionHandler::parse_osc9_text(CLIAgent::Codex, "   ").is_none());
}

#[test]
fn codex_try_parse_ignores_titled_notifications() {
    let mut handler = Osc9FallbackSessionHandler {
        agent: CLIAgent::Codex,
    };
    assert!(
        handler
            .try_parse(Some("some-title"), "Agent turn complete", false)
            .is_none()
    );
}

#[test]
fn codex_try_parse_handles_osc9() {
    let mut handler = Osc9FallbackSessionHandler {
        agent: CLIAgent::Codex,
    };
    let event = handler
        .try_parse(None, "Agent turn complete", false)
        .unwrap();
    assert_eq!(event.event, CLIAgentEventType::Stop);
}

#[test]
fn codex_try_parse_ignores_osc9_when_plugin_already_active() {
    let _guard = FeatureFlag::CodexPlugin.override_enabled(true);
    let mut handler = Osc9FallbackSessionHandler {
        agent: CLIAgent::Codex,
    };
    let body = r#"{"v":1,"agent":"codex","event":"permission_request","summary":"Approve?","tool_name":"Bash"}"#;

    let event = handler
        .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), body, false)
        .unwrap();

    assert_eq!(event.event, CLIAgentEventType::PermissionRequest);
    // Once the session is rich, OSC 9 fallback is dropped.
    assert!(
        handler
            .try_parse(None, "Agent turn complete", true)
            .is_none()
    );
}

#[test]
fn codex_try_parse_ignores_structured_event_without_codex_plugin() {
    let _guard = FeatureFlag::CodexPlugin.override_enabled(false);
    let mut handler = Osc9FallbackSessionHandler {
        agent: CLIAgent::Codex,
    };
    let body = r#"{"v":1,"agent":"codex","event":"permission_request","summary":"Approve?","tool_name":"Bash"}"#;

    assert!(
        handler
            .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), body, false)
            .is_none()
    );
    assert!(
        handler
            .try_parse(None, "Agent turn complete", false)
            .is_some()
    );
}

#[test]
fn codex_try_parse_ignores_other_structured_agents() {
    let mut handler = Osc9FallbackSessionHandler {
        agent: CLIAgent::Codex,
    };
    let body = r#"{"v":1,"agent":"claude","event":"stop"}"#;

    assert!(
        handler
            .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), body, false)
            .is_none()
    );
    assert!(
        handler
            .try_parse(None, "Agent turn complete", false)
            .is_some()
    );
}

#[test]
fn auggie_is_supported() {
    assert!(is_agent_supported(&CLIAgent::Auggie));
}

#[test]
fn grok_listener_prefers_rich_events_over_osc9_fallback() {
    let mut handler = create_handler(&CLIAgent::Grok).expect("Grok should support notifications");
    let osc9 = handler
        .try_parse(None, "Turn complete · Grok", false)
        .unwrap();
    assert_eq!(osc9.event, CLIAgentEventType::Stop);
    assert_eq!(osc9.agent, CLIAgent::Grok);
    assert_eq!(osc9.payload.query.as_deref(), Some("Turn complete · Grok"));
    assert_eq!(osc9.source, CLIAgentEventSource::CodexOsc9Fallback);

    let body = r#"{"v":1,"agent":"grok","event":"session_start","session_id":"s1","plugin_version":"1.0.0"}"#;
    let rich = handler
        .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), body, false)
        .unwrap();
    assert_eq!(rich.event, CLIAgentEventType::SessionStart);
    assert_eq!(rich.agent, CLIAgent::Grok);
    assert_eq!(rich.payload.plugin_version.as_deref(), Some("1.0.0"));

    assert!(
        handler
            .try_parse(None, "Turn complete · Grok", true)
            .is_none()
    );
}

#[test]
fn grok_try_parse_ignores_other_agents() {
    let mut handler = create_handler(&CLIAgent::Grok).expect("Grok should support notifications");
    let body = r#"{"v":1,"agent":"claude","event":"stop"}"#;
    assert!(
        handler
            .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), body, false)
            .is_none()
    );
}

#[test]
fn auggie_default_handler_skips_session_start() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Auggie,
        event: CLIAgentEventType::SessionStart,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_none());
}

#[test]
fn auggie_default_handler_forwards_stop() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Auggie,
        event: CLIAgentEventType::Stop,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_some());
}

#[test]
fn pi_is_supported() {
    assert!(is_agent_supported(&CLIAgent::Pi));
}

#[test]
fn pi_default_handler_skips_session_start() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Pi,
        event: CLIAgentEventType::SessionStart,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_none());
}

#[test]
fn pi_default_handler_forwards_stop() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Pi,
        event: CLIAgentEventType::Stop,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_some());
}

#[test]
fn antigravity_is_supported() {
    assert!(is_agent_supported(&CLIAgent::Antigravity));
}

#[test]
fn antigravity_default_handler_skips_session_start() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Antigravity,
        event: CLIAgentEventType::SessionStart,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_none());
}

#[test]
fn antigravity_default_handler_forwards_stop() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Antigravity,
        event: CLIAgentEventType::Stop,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_some());
}

#[test]
fn deepseek_osc9_completion_does_not_claim_prompt_text() {
    let mut handler = DeepSeekSessionHandler;
    let event = handler
        .try_parse(None, "deepseek: turn complete", false)
        .expect("DeepSeek OSC 9 body should parse");

    assert_eq!(event.event, CLIAgentEventType::Stop);
    assert_eq!(event.payload.query, None);
    assert_eq!(
        event.payload.response.as_deref(),
        Some("deepseek: turn complete")
    );
}

#[test]
fn deepseek_osc9_response_text_becomes_notification_title() {
    let mut handler = DeepSeekSessionHandler;
    let event = handler
        .try_parse(
            None,
            "最新回复内容\ndeepseek: turn complete (1m 15s, $0.01)",
            false,
        )
        .expect("DeepSeek OSC 9 body should parse");

    assert_eq!(event.event, CLIAgentEventType::Stop);
    assert_eq!(event.payload.query.as_deref(), Some("最新回复内容"));
    assert_eq!(
        event.payload.response.as_deref(),
        Some("最新回复内容\ndeepseek: turn complete (1m 15s, $0.01)")
    );
}

#[test]
fn deepseek_osc9_plain_response_text_becomes_notification_title() {
    let mut handler = DeepSeekSessionHandler;
    let event = handler
        .try_parse(None, "最新回复内容", false)
        .expect("DeepSeek OSC 9 body should parse");

    assert_eq!(event.event, CLIAgentEventType::Stop);
    assert_eq!(event.payload.query.as_deref(), Some("最新回复内容"));
    assert_eq!(event.payload.response.as_deref(), Some("最新回复内容"));
}

#[test]
fn deepseek_legacy_osc9_session_is_not_rich_status() {
    let session = CLIAgentSession {
        agent: CLIAgent::DeepSeek,
        status: super::super::CLIAgentSessionStatus::InProgress,
        session_context: super::super::CLIAgentSessionContext::default(),
        input_state: super::super::CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        remote_host: None,
        plugin_version: None,
        draft_text: None,
        custom_command_prefix: None,
        received_rich_notification: false,
    };

    assert!(!session.supports_rich_status());
}

#[test]
fn deepseek_structured_session_is_rich_status() {
    let session = CLIAgentSession {
        agent: CLIAgent::DeepSeek,
        status: super::super::CLIAgentSessionStatus::InProgress,
        session_context: super::super::CLIAgentSessionContext {
            session_id: Some("sess_1234".to_owned()),
            ..Default::default()
        },
        input_state: super::super::CLIAgentInputState::Closed,
        should_auto_toggle_input: false,
        listener: None,
        remote_host: None,
        plugin_version: None,
        draft_text: None,
        custom_command_prefix: None,
        received_rich_notification: true,
    };

    assert!(session.supports_rich_status());
}

#[test]
fn droid_is_supported() {
    assert!(is_agent_supported(&CLIAgent::Droid));
}

#[test]
fn droid_default_handler_skips_session_start() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Droid,
        event: CLIAgentEventType::SessionStart,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_none());
}

#[test]
fn droid_default_handler_forwards_stop() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Droid,
        event: CLIAgentEventType::Stop,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_some());
}

#[test]
fn droid_default_handler_forwards_permission_request() {
    let mut handler = DefaultSessionListener;
    let event = CLIAgentEvent {
        source: CLIAgentEventSource::RichPlugin,
        v: 1,
        agent: CLIAgent::Droid,
        event: CLIAgentEventType::PermissionRequest,
        session_id: None,
        cwd: None,
        project: None,
        payload: CLIAgentEventPayload::default(),
    };
    assert!(handler.handle_event(event).is_some());
}

#[test]
fn antigravity_notifications_are_supported() {
    assert!(is_agent_supported(&CLIAgent::Antigravity));
    let mut handler = create_handler(&CLIAgent::Antigravity).expect("should create handler");

    let start_body = r#"{"v":1,"agent":"agy","event":"session_start"}"#;
    let parsed_start = handler
        .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), start_body, false)
        .expect("should successfully parse session_start payload");
    assert_eq!(parsed_start.agent, CLIAgent::Antigravity);
    assert_eq!(parsed_start.event, CLIAgentEventType::SessionStart);
    assert!(handler.handle_event(parsed_start).is_none());

    let task_started_body = r#"{"v":1,"agent":"antigravity","event":"task_started"}"#;
    let parsed_task_started = handler
        .try_parse(
            Some(CLI_AGENT_NOTIFICATION_SENTINEL),
            task_started_body,
            false,
        )
        .expect("should successfully parse task_started payload");
    assert_eq!(parsed_task_started.agent, CLIAgent::Antigravity);
    assert_eq!(parsed_task_started.event, CLIAgentEventType::SessionStart);
    assert!(handler.handle_event(parsed_task_started).is_none());

    let stop_body = r#"{"v":1,"agent":"agy","event":"stop","session_id":"agy-123"}"#;
    let parsed_stop = handler
        .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), stop_body, false)
        .expect("should successfully parse stop payload");
    assert_eq!(parsed_stop.agent, CLIAgent::Antigravity);
    assert_eq!(parsed_stop.event, CLIAgentEventType::Stop);
    assert!(handler.handle_event(parsed_stop).is_some());

    let task_complete_body =
        r#"{"v":1,"agent":"antigravity","event":"task_complete","session_id":"agy-456"}"#;
    let parsed_task_complete = handler
        .try_parse(
            Some(CLI_AGENT_NOTIFICATION_SENTINEL),
            task_complete_body,
            false,
        )
        .expect("should successfully parse task_complete payload");
    assert_eq!(parsed_task_complete.agent, CLIAgent::Antigravity);
    assert_eq!(parsed_task_complete.event, CLIAgentEventType::Stop);
    assert!(handler.handle_event(parsed_task_complete).is_some());

    let prompt_req_body = r#"{"v":1,"agent":"agy","event":"prompt_required"}"#;
    let parsed_prompt_req = handler
        .try_parse(
            Some(CLI_AGENT_NOTIFICATION_SENTINEL),
            prompt_req_body,
            false,
        )
        .expect("should successfully parse prompt_required payload");
    assert_eq!(parsed_prompt_req.agent, CLIAgent::Antigravity);
    assert_eq!(parsed_prompt_req.event, CLIAgentEventType::NeedsInput);
    assert!(handler.handle_event(parsed_prompt_req).is_some());
}

#[test]
fn muse_is_supported_via_default_listener() {
    assert!(is_agent_supported(&CLIAgent::Muse));
    let mut handler = create_handler(&CLIAgent::Muse).expect("Muse should support OSC 777");

    let stop_body = r#"{"v":1,"agent":"muse","event":"stop"}"#;
    let parsed_stop = handler
        .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), stop_body, false)
        .expect("should parse muse stop");
    assert_eq!(parsed_stop.agent, CLIAgent::Muse);
    assert_eq!(parsed_stop.event, CLIAgentEventType::Stop);
    assert!(handler.handle_event(parsed_stop).is_some());

    let claude_body = r#"{"v":1,"agent":"claude","event":"stop"}"#;
    let parsed_claude = handler
        .try_parse(Some(CLI_AGENT_NOTIFICATION_SENTINEL), claude_body, false)
        .expect("structured events still parse");
    assert_eq!(parsed_claude.agent, CLIAgent::Claude);

    assert!(
        handler.try_parse(None, "Turn complete", false).is_none(),
        "Muse must not treat OSC 9 text as a stop event"
    );
}
