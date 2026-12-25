// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: removed a Windows-only test attribute.

use std::ffi::OsStr;

use warp_cli::agent::{Harness, HarnessTransport};

use super::{
    AcpAdapter, HARNESS_FAILURE_OUTPUT_MAX_BYTES, HARNESS_FAILURE_OUTPUT_TRUNCATION_MARKER,
    HarnessKind, TransportFallbackReason, auth_check_command_for, fixed_transport,
    harness_env_vars, harness_kind, prepare_harness_failure_output, transport_fallback_notice,
    transport_fallback_reason, truncate_harness_failure_output, validate_cli_installed,
};
use crate::ai::agent_sdk::driver::AgentDriverError;

fn assert_harness_setup_failed(err: &AgentDriverError) -> (&str, &str) {
    match err {
        AgentDriverError::HarnessSetupFailed { harness, reason } => (harness, reason),
        other => panic!("expected HarnessSetupFailed, got: {other}"),
    }
}

#[test]
fn validate_cli_installed_succeeds_for_known_binary() {
    assert!(validate_cli_installed("ls", None).is_ok());
}

#[test]
fn validate_cli_installed_fails_for_missing_binary() {
    let err = validate_cli_installed("__nonexistent_cli_abc123__", None).unwrap_err();
    let (harness, reason) = assert_harness_setup_failed(&err);
    assert_eq!(harness, "__nonexistent_cli_abc123__");
    assert!(reason.contains("not found"));
    assert!(!reason.contains("Install it first"));
}

#[test]
fn validate_cli_installed_includes_docs_url_in_error() {
    let url = "https://example.com/install";
    let err = validate_cli_installed("__nonexistent_cli_abc123__", Some(url)).unwrap_err();
    let (_, reason) = assert_harness_setup_failed(&err);
    assert!(reason.contains(url));
    assert!(reason.contains("Install it first"));
}

// --- Runtime error pattern tests ---

#[test]
fn claude_runtime_error_patterns_returns_slice() {
    use super::ThirdPartyHarness;
    use super::claude_code::ClaudeHarness;
    // Patterns are initially empty until validated needles are filled in.
    // The trait method must still be callable.
    let _: &[&str] = ClaudeHarness.runtime_error_patterns();
}

#[test]
fn codex_runtime_error_patterns_returns_slice() {
    use super::ThirdPartyHarness;
    use super::codex::CodexHarness;
    let _: &[&str] = CodexHarness.runtime_error_patterns();
}

#[test]
fn gemini_runtime_error_patterns_is_empty_by_default() {
    use super::ThirdPartyHarness;
    use super::gemini::GeminiHarness;
    assert!(GeminiHarness.runtime_error_patterns().is_empty());
}

#[test]
fn auth_check_command_for_gemini_is_none() {
    assert!(auth_check_command_for(Harness::Gemini).is_none());
}

#[test]
fn acp_transport_does_not_affect_the_oz_harness() {
    assert!(matches!(
        harness_kind(Harness::Oz, HarnessTransport::Acp),
        Ok(HarnessKind::Oz)
    ));
}

#[test]
fn claude_model_env_vars_depend_on_transport() {
    let model_id = "claude-fable-5-1";
    let pty = harness_env_vars(Harness::Claude, HarnessTransport::Pty, Some(model_id));
    assert_eq!(
        pty.get(OsStr::new("ANTHROPIC_MODEL")).map(|v| v.to_str()),
        Some(Some("claude-fable-5-1"))
    );
    assert!(!pty.contains_key(OsStr::new("ANTHROPIC_CUSTOM_MODEL_OPTION")));

    let acp = harness_env_vars(Harness::Claude, HarnessTransport::Acp, Some(model_id));
    assert_eq!(
        acp.get(OsStr::new("ANTHROPIC_MODEL")).map(|v| v.to_str()),
        Some(Some("claude-fable-5-1"))
    );
    assert_eq!(
        acp.get(OsStr::new("ANTHROPIC_CUSTOM_MODEL_OPTION"))
            .map(|v| v.to_str()),
        Some(Some("claude-fable-5-1"))
    );

    let acp_default = harness_env_vars(Harness::Claude, HarnessTransport::Acp, Some("default"));
    assert!(!acp_default.contains_key(OsStr::new("ANTHROPIC_CUSTOM_MODEL_OPTION")));

    assert!(harness_env_vars(Harness::Claude, HarnessTransport::Acp, None).is_empty());
}

#[test]
fn auth_check_command_for_oz_is_none() {
    assert!(auth_check_command_for(Harness::Oz).is_none());
}

#[test]
fn auth_check_command_for_unsupported_is_none() {
    // OpenCode is mapped to HarnessKind::Unsupported and therefore has no
    // auth check command of its own.
    assert!(auth_check_command_for(Harness::OpenCode).is_none());
}

#[test]
fn auth_check_command_for_unknown_is_none() {
    // Harness::Unknown causes harness_kind to return Err; the helper still
    // returns None instead of panicking.
    assert!(auth_check_command_for(Harness::Unknown).is_none());
}

#[test]
fn short_harness_failure_output_is_preserved() {
    let output = "Harness startup\nRequest failed: invalid credentials";

    assert_eq!(truncate_harness_failure_output(output), output);
}

#[test]
fn harness_failure_output_at_byte_limit_is_preserved() {
    let output = format!(
        "START{}END",
        "x".repeat(HARNESS_FAILURE_OUTPUT_MAX_BYTES - "START".len() - "END".len())
    );

    assert_eq!(output.len(), 4_096);
    assert_eq!(truncate_harness_failure_output(&output), output);
}

#[test]
fn harness_failure_output_one_byte_over_limit_retains_its_start_and_end() {
    let output = format!(
        "START{}END",
        "x".repeat(HARNESS_FAILURE_OUTPUT_MAX_BYTES + 1 - "START".len() - "END".len())
    );

    let truncated = truncate_harness_failure_output(&output);

    assert_eq!(output.len(), 4_097);
    assert!(truncated.len() <= 4_096);
    assert!(truncated.starts_with("START"));
    assert!(truncated.ends_with("END"));
    assert!(truncated.contains(HARNESS_FAILURE_OUTPUT_TRUNCATION_MARKER));
}

#[test]
fn prepared_harness_failure_output_is_trimmed() {
    let prepared = prepare_harness_failure_output("  Harness failed\n");

    assert_eq!(prepared, "Harness failed");
}

#[test]
fn only_claude_and_codex_over_acp_fall_back_without_an_adapter() {
    let missing = AcpAdapter::Missing;
    let available = AcpAdapter::Available;
    let acp = HarnessTransport::Acp;
    let pty = HarnessTransport::Pty;
    for harness in [Harness::Claude, Harness::Codex] {
        assert_eq!(
            transport_fallback_reason(harness, acp, missing),
            Some(TransportFallbackReason::AdapterMissing),
            "{harness} over ACP without an adapter"
        );
        assert_eq!(
            transport_fallback_reason(harness, acp, available),
            None,
            "{harness} over ACP with an adapter"
        );
        assert_eq!(
            transport_fallback_reason(harness, pty, missing),
            None,
            "{harness} over PTY"
        );
    }
    for harness in [
        Harness::Gemini,
        Harness::Pi,
        Harness::Antigravity,
        Harness::Oz,
        Harness::Unknown,
    ] {
        assert_eq!(
            transport_fallback_reason(harness, acp, missing),
            None,
            "{harness} has no PTY fallback"
        );
    }
}

#[test]
fn pi_and_antigravity_have_a_fixed_acp_transport() {
    for harness in [Harness::Pi, Harness::Antigravity] {
        assert_eq!(fixed_transport(harness), Some(HarnessTransport::Acp));
        for transport in [HarnessTransport::Pty, HarnessTransport::Acp] {
            let kind = harness_kind(harness, transport).unwrap();
            assert!(matches!(&kind, HarnessKind::ThirdParty(inner) if inner.harness() == harness));
        }
    }
    for harness in [
        Harness::Claude,
        Harness::Codex,
        Harness::Gemini,
        Harness::Oz,
        Harness::Unknown,
    ] {
        assert_eq!(fixed_transport(harness), None, "{harness}");
    }
}

#[test]
fn the_transport_fallback_notice_names_zapng_and_the_harness() {
    crate::i18n::init(Some("en"));
    let notice =
        transport_fallback_notice(Harness::Claude, TransportFallbackReason::AdapterMissing);
    assert!(notice.starts_with("ZapNG:"), "{notice}");
    assert!(notice.contains("Claude Code"), "{notice}");
    assert!(!notice.contains("Warp"), "{notice}");
    assert!(
        notice.contains("npm install -g @agentclientprotocol/claude-agent-acp"),
        "{notice}"
    );
    let codex = transport_fallback_notice(Harness::Codex, TransportFallbackReason::AdapterMissing);
    assert!(
        codex.contains("npm install -g @agentclientprotocol/codex-acp"),
        "{codex}"
    );
    assert_eq!(
        TransportFallbackReason::AdapterMissing.as_str(),
        "adapter_missing"
    );
}
