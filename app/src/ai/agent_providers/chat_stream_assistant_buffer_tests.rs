// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use genai::chat::{ChatRole, ToolCall};

use super::*;

fn reasoning_part(msg: &ChatMessage) -> Option<&str> {
    for p in msg.content.parts() {
        if let ContentPart::ReasoningContent(r) = p {
            return Some(r.as_str());
        }
    }
    None
}

/// gate=false + 真实 reasoning → **丢弃**(zerx-lab/warp #25 修复点)。
/// Cerebras / Groq / OpenRouter 等 OpenAI-strict provider 见到字段就 400。
#[test]
fn no_echo_drops_real_reasoning_text() {
    let mut buf = AssistantBuffer::new(false);
    buf.text = Some("Hi".to_string());
    buf.reasoning = Some("internal thought".to_string());
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].role, ChatRole::Assistant);
    assert!(
        reasoning_part(&msgs[0]).is_none(),
        "must not echo reasoning"
    );
}

/// gate=false + tool_calls + 真实 reasoning → tool_calls 这条也不挂 reasoning。
#[test]
fn no_echo_drops_reasoning_on_tool_calls_message() {
    let mut buf = AssistantBuffer::new(false);
    buf.text = Some("calling".to_string());
    buf.tool_calls = vec![ToolCall {
        call_id: "c1".to_string(),
        fn_name: "echo".to_string(),
        fn_arguments: serde_json::json!({}),
        thought_signatures: None,
    }];
    buf.reasoning = Some("planning".to_string());
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(msgs.len(), 2, "text + tool_calls flush 成两条");
    for m in &msgs {
        assert!(
            reasoning_part(m).is_none(),
            "any-msg reasoning must be absent"
        );
    }
}

/// gate=true + 真实 reasoning → 挂真实值(DeepSeek / Kimi 路径)。
#[test]
fn echo_keeps_real_reasoning() {
    let mut buf = AssistantBuffer::new(true);
    buf.text = Some("ok".to_string());
    buf.reasoning = Some("thinking...".to_string());
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(msgs.len(), 1);
    assert_eq!(reasoning_part(&msgs[0]), Some("thinking..."));
}

/// gate=true + 无 reasoning → 挂占位符(满足"字段必须存在"校验)。
#[test]
fn echo_inserts_placeholder_when_empty() {
    let mut buf = AssistantBuffer::new(true);
    buf.text = Some("ok".to_string());
    buf.reasoning = None;
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(msgs.len(), 1);
    assert_eq!(reasoning_part(&msgs[0]), Some(REASONING_ECHO_PLACEHOLDER));
}

/// gate=true + tool_calls + 真实 reasoning → text 这条占位,tool_calls 那条挂真实值。
#[test]
fn echo_with_tool_calls_splits_correctly() {
    let mut buf = AssistantBuffer::new(true);
    buf.text = Some("calling".to_string());
    buf.tool_calls = vec![ToolCall {
        call_id: "c1".to_string(),
        fn_name: "echo".to_string(),
        fn_arguments: serde_json::json!({}),
        thought_signatures: None,
    }];
    buf.reasoning = Some("plan".to_string());
    let mut msgs = Vec::new();
    buf.flush_into(&mut msgs);
    assert_eq!(msgs.len(), 2);
    // text 这条:占位
    assert_eq!(reasoning_part(&msgs[0]), Some(REASONING_ECHO_PLACEHOLDER));
    // tool_calls 这条:真实 reasoning + 含 ToolCall part
    assert_eq!(reasoning_part(&msgs[1]), Some("plan"));
    assert!(
        !msgs[1].content.tool_calls().is_empty(),
        "second message must carry tool_calls"
    );
}
