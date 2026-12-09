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
    let text = harness.initial_prompt_text(
        "inspect these",
        Some("system"),
        Some("recovery"),
        &SessionOrigin::New,
    );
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

    let text = harness.initial_prompt_text(
        "hello",
        Some("staged in config"),
        Some(" "),
        &SessionOrigin::New,
    );

    assert_eq!(text, "hello");
}

#[test]
fn a_resumed_session_is_not_sent_the_system_prompt_again() {
    let harness = AcpHarness::new(Harness::Claude).unwrap();

    for method in [ReopenMethod::Resume, ReopenMethod::Load] {
        let resumed = harness.initial_prompt_text(
            "inspect these",
            Some("system"),
            Some("recovery"),
            &SessionOrigin::Resumed(method),
        );
        assert_eq!(resumed, "recovery\n\ninspect these", "{method}");
    }
    let fresh = harness.initial_prompt_text(
        "inspect these",
        Some("system"),
        Some("recovery"),
        &SessionOrigin::ResumeMissed(ResumeMiss::NoRecord),
    );
    assert_eq!(fresh, "recovery\n\nsystem\n\ninspect these");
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
