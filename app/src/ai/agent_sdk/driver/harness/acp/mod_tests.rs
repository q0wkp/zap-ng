use serde_json::json;
use tempfile::tempdir;
use url::Url;

use super::attachments::ResolvedFile;
use super::protocol::{ContentBlock, PromptCapabilities};
use super::resume::{ReopenMethod, ResumeMiss, SessionOrigin};
use super::*;
use crate::ai::agent_sdk::driver::harness::{
    AcpAdapter, HarnessTransport, TransportFallbackReason, transport_fallback_notice,
    transport_fallback_reason,
};

#[test]
fn initial_prompt_links_files_after_composed_text() {
    let dir = std::env::temp_dir().join("acp-initial-attachments");
    let screenshot = dir.join("image #雪%.png");
    let notes = dir.join("notes.txt");
    let harness = AcpHarness::new(Harness::Claude).unwrap();
    let text = harness.initial_prompt_text("inspect these", Some("system"), Some("recovery"), true);
    let files = [
        ResolvedFile {
            name: "image #雪%.png".to_owned(),
            path: screenshot.clone(),
            mime_type: "image/png".to_owned(),
            contents: None,
        },
        ResolvedFile {
            name: "notes.txt".to_owned(),
            path: notes.clone(),
            mime_type: "text/plain".to_owned(),
            contents: None,
        },
    ];

    let blocks =
        attachments::prompt_content(PromptCapabilities::default(), text, Vec::new(), &files);

    assert_eq!(blocks.len(), 3);
    let ContentBlock::ResourceLink { uri: image_uri, .. } = &blocks[1] else {
        panic!("expected an image resource link");
    };
    let ContentBlock::ResourceLink { uri: notes_uri, .. } = &blocks[2] else {
        panic!("expected a non-image resource link");
    };
    assert_eq!(
        serde_json::to_value(&blocks).unwrap(),
        json!([
            {"type": "text", "text": "recovery\n\nsystem\n\ninspect these"},
            {"type": "resource_link", "uri": image_uri, "name": "image #雪%.png"},
            {"type": "resource_link", "uri": notes_uri, "name": "notes.txt"}
        ])
    );
    assert_eq!(
        Url::parse(image_uri).unwrap().to_file_path().unwrap(),
        screenshot
    );
    assert_eq!(
        Url::parse(notes_uri).unwrap().to_file_path().unwrap(),
        notes
    );
    assert!(image_uri.contains("image%20%23%E9%9B%AA%25.png"));
}

#[test]
fn initial_prompt_without_files_keeps_the_existing_text() {
    let harness = AcpHarness::new(Harness::Codex).unwrap();

    let text = harness.initial_prompt_text("hello", Some("staged in config"), Some(" "), true);

    assert_eq!(text, "hello");
}

/// The session capabilities of an agent that announced `session_capabilities`.
fn announced(session_capabilities: Value) -> SessionCapabilities {
    serde_json::from_value(session_capabilities).unwrap()
}

/// Claude's opening turn in a session opened as `origin`, by an agent that was or was not sent
/// the system prompt on the request that opened it.
fn claude_opening_turn(origin: &SessionOrigin, system_prompt_sent_with_session: bool) -> String {
    AcpHarness::new(Harness::Claude)
        .unwrap()
        .initial_prompt_text(
            "inspect these",
            Some("system"),
            Some("recovery"),
            system_prompt_belongs_in_turn(origin, system_prompt_sent_with_session),
        )
}

#[test]
fn a_resumed_session_is_not_sent_the_system_prompt_again() {
    for method in [ReopenMethod::Resume, ReopenMethod::Load] {
        assert_eq!(
            claude_opening_turn(&SessionOrigin::Resumed(method), false),
            "recovery\n\ninspect these",
            "{method:?}"
        );
    }

    assert_eq!(
        claude_opening_turn(&SessionOrigin::ResumeMissed(ResumeMiss::NoRecord), false),
        "recovery\n\nsystem\n\ninspect these"
    );
}

#[test]
fn a_system_prompt_sent_with_the_session_is_left_out_of_the_opening_turn() {
    for origin in [
        SessionOrigin::New,
        SessionOrigin::Resumed(ReopenMethod::Resume),
        SessionOrigin::Resumed(ReopenMethod::Load),
        SessionOrigin::ResumeMissed(ResumeMiss::NoRecord),
    ] {
        assert_eq!(
            claude_opening_turn(&origin, true),
            "recovery\n\ninspect these",
            "{origin:?}"
        );
    }
}

#[test]
fn claude_sessions_carry_the_system_prompt_for_agents_that_take_one() {
    let harness = AcpHarness::new(Harness::Claude).unwrap();
    let system_prompt = harness.session_system_prompt(Some("system"));

    for session_capabilities in [
        json!({"systemPrompt": {"mode": {"override": {}}}}),
        json!({"systemPrompt": {}}),
    ] {
        let sent = session_meta_for_system_prompt(
            system_prompt.as_deref(),
            &announced(session_capabilities),
        );
        assert_eq!(
            serde_json::to_value(sent).unwrap(),
            json!({"systemPrompt": {"append": "system", "snapshot": false}})
        );
    }
}

#[test]
fn agents_that_announce_no_system_prompt_are_not_sent_one_with_the_session() {
    let harness = AcpHarness::new(Harness::Claude).unwrap();
    let system_prompt = harness.session_system_prompt(Some("system"));

    for session_capabilities in [json!({}), json!({"resume": {}})] {
        let sent = session_meta_for_system_prompt(
            system_prompt.as_deref(),
            &announced(session_capabilities),
        );
        assert!(sent.is_none());
    }
}

#[test]
fn a_blank_system_prompt_is_not_sent_with_the_session() {
    let harness = AcpHarness::new(Harness::Claude).unwrap();

    for system_prompt in [None, Some(""), Some(" \n")] {
        assert_eq!(harness.session_system_prompt(system_prompt), None);
    }
}

#[test]
fn harnesses_that_stage_the_system_prompt_in_their_config_send_none_with_the_session() {
    for harness in [Harness::Codex, Harness::Pi] {
        let harness = AcpHarness::new(harness).unwrap();
        assert_eq!(harness.session_system_prompt(Some("system")), None);
    }
}

#[cfg(unix)]
#[test]
fn claude_adapter_resolves_under_each_published_name_and_falls_back_when_neither_is_present() {
    use std::os::unix::fs::PermissionsExt as _;

    crate::i18n::init(Some("en"));
    let root = tempdir().unwrap();
    let empty = root.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let empty_path = std::env::join_paths([&empty]).unwrap();
    let harness = AcpHarness::new(Harness::Claude).unwrap();

    assert_eq!(
        harness.acp_adapter_on_path(&empty_path),
        AcpAdapter::Missing
    );
    let reason =
        transport_fallback_reason(Harness::Claude, HarnessTransport::Acp, AcpAdapter::Missing);
    assert_eq!(reason, Some(TransportFallbackReason::AdapterMissing));
    let notice =
        transport_fallback_notice(Harness::Claude, TransportFallbackReason::AdapterMissing);
    assert!(notice.contains("Claude Code"), "{notice}");

    // Each published name alone is enough to drive the run over ACP.
    for name in ["claude-code-acp", "claude-agent-acp"] {
        let bin = root.path().join(name);
        std::fs::create_dir_all(&bin).unwrap();
        let program = bin.join(name);
        std::fs::write(&program, b"").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths([&bin]).unwrap();
        assert_eq!(
            harness.acp_adapter_on_path(&path),
            AcpAdapter::Available,
            "{name} alone should be found"
        );
    }
}

#[test]
fn a_permission_answer_picks_the_option_of_its_scope() {
    let options: Vec<PermissionOption> = serde_json::from_value(json!([
        { "optionId": "always", "name": "Always", "kind": "allow_always" },
        { "optionId": "once", "name": "Once", "kind": "allow_once" },
        { "optionId": "never", "name": "Never", "kind": "reject_always" },
        { "optionId": "no", "name": "No", "kind": "reject_once" },
    ]))
    .unwrap();
    let chosen = |answer, options: &[PermissionOption]| match permission_outcome(answer, options) {
        PermissionOutcome::Selected { option_id } => option_id,
        PermissionOutcome::Cancelled => "cancelled".to_owned(),
    };
    assert_eq!(chosen(PermissionAnswer::Allowed, &options), "always");
    assert_eq!(chosen(PermissionAnswer::Approved, &options), "once");
    assert_eq!(chosen(PermissionAnswer::Refused, &options), "no");
    assert_eq!(chosen(PermissionAnswer::Cancelled, &options), "cancelled");

    assert_eq!(chosen(PermissionAnswer::Approved, &options[..1]), "always");
    assert_eq!(
        chosen(PermissionAnswer::Refused, &options[..2]),
        "cancelled",
        "a refusal never falls back to an option that allows"
    );
}
