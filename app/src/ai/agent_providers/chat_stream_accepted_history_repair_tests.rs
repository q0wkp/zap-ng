// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use genai::chat::{ChatMessage, ChatRole, ToolCall};

use super::*;
use crate::ai::byop_readiness::{RepairRecord, ToolCallKey, ToolCallRef};

fn make_tool_call(call_id: &str) -> ToolCall {
    ToolCall {
        call_id: call_id.to_owned(),
        fn_name: "dummy".to_owned(),
        fn_arguments: serde_json::json!({}),
        thought_signatures: None,
    }
}

fn assistant_with_calls(call_ids: &[&str]) -> ChatMessage {
    let calls: Vec<ToolCall> = call_ids.iter().map(|cid| make_tool_call(cid)).collect();
    ChatMessage::from(calls)
}

fn tool_response(call_id: &str, content: &str) -> ChatMessage {
    ChatMessage::from(ToolResponse::new(call_id.to_owned(), content.to_owned()))
}

/// 单条 Tool message 中所有 ToolResponse 的 (call_id, content) 折平,便于断言。
fn responses_of(msg: &ChatMessage) -> Vec<(String, String)> {
    msg.content
        .tool_responses()
        .iter()
        .map(|r| (r.call_id.clone(), r.content.clone()))
        .collect()
}

fn accepted_repair(key: ToolCallKey, source: RepairSource) -> AcceptedRepair {
    AcceptedRepair {
        record: RepairRecord::new(source, key.clone()),
        tool_call: ToolCallRef::new(key, RedactedToolKind::new("shell")),
    }
}

fn outbound_groups_for_messages(messages: &[ChatMessage]) -> Vec<OutboundAssistantToolGroup> {
    let mut groups = Vec::new();
    let mut assistant_group_number = 0;
    for (message_index, message) in messages.iter().enumerate() {
        if message.role != ChatRole::Assistant || message.content.tool_calls().is_empty() {
            continue;
        }

        assistant_group_number += 1;
        let assistant_message_id = format!("assistant-{assistant_group_number}");
        groups.push(OutboundAssistantToolGroup {
            message_index,
            tool_call_keys: message
                .content
                .tool_calls()
                .iter()
                .map(|tool_call| {
                    ToolCallKey::new("task-1", &assistant_message_id, &tool_call.call_id)
                })
                .collect(),
        });
    }

    groups
}

fn repairs_for_groups(groups: &[OutboundAssistantToolGroup]) -> Vec<AcceptedRepair> {
    groups
        .iter()
        .flat_map(|group| {
            group
                .tool_call_keys
                .iter()
                .cloned()
                .map(|key| accepted_repair(key, RepairSource::ForkedHistory))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn repair_messages(messages: &mut Vec<ChatMessage>) {
    let groups = outbound_groups_for_messages(messages);
    let repairs = repairs_for_groups(&groups);
    repair_tool_call_pairs_for_accepted_history_gaps(messages, &repairs, &groups)
        .expect("repair helper expects all gaps to be authorized in tests");
}

fn assert_structured_repair_payload(content: &str, reason: &str) {
    let payload: serde_json::Value =
        serde_json::from_str(content).expect("repair placeholder should be JSON");
    assert_eq!(payload["status"], "unavailable");
    assert_eq!(payload["reason"], reason);
    assert_eq!(
        payload["note"],
        "tool result was unavailable in repaired conversation history"
    );
}

/// 正常 push 路径:[user, asst(a,b), tool_a, tool_b] → 合并为单条 bundled,不补码。
#[test]
fn normal_push_path_merges_adjacent_tool_messages_without_placeholder() {
    let mut msgs = vec![
        ChatMessage::user("hi"),
        assistant_with_calls(&["a", "b"]),
        tool_response("a", "resp_a"),
        tool_response("b", "resp_b"),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 3, "两条相邻 Tool 合并为一条");
    assert_eq!(msgs[0].role, ChatRole::User);
    assert_eq!(msgs[1].role, ChatRole::Assistant);
    assert_eq!(msgs[2].role, ChatRole::Tool);
    assert_eq!(
        responses_of(&msgs[2]),
        vec![
            ("a".to_owned(), "resp_a".to_owned()),
            ("b".to_owned(), "resp_b".to_owned()),
        ],
        "bundled response 顺序必须与 Assistant.tool_calls 一致"
    );
}

/// fork 截断场景 A:Assistant 有 tool_calls 但**所有** ToolCallResult 缺失 →
/// 在 Assistant 后插入一条全 placeholder 的 Tool message。
#[test]
fn fork_truncated_missing_all_tool_responses_inserts_placeholders() {
    let mut msgs = vec![ChatMessage::user("q"), assistant_with_calls(&["a", "b"])];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 3, "Assistant 后必须补一条 Tool message");
    assert_eq!(msgs[2].role, ChatRole::Tool);
    let responses = responses_of(&msgs[2]);
    assert_eq!(
        responses.iter().map(|(c, _)| c.clone()).collect::<Vec<_>>(),
        vec!["a".to_owned(), "b".to_owned()]
    );
    for (_, content) in &responses {
        assert_structured_repair_payload(content, "forked_history_repair");
    }
}

/// fork 截断场景 B:Assistant 有 (a, b) 但只有 tool_a 被保留 → b 补 placeholder,
/// 顺序仍按 Assistant.tool_calls 重组为 (real_a, placeholder_b)。
#[test]
fn fork_truncated_partial_tool_responses_fills_missing_only() {
    let mut msgs = vec![
        ChatMessage::user("q"),
        assistant_with_calls(&["a", "b"]),
        tool_response("a", "real_a"),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[2].role, ChatRole::Tool);
    let responses = responses_of(&msgs[2]);
    assert_eq!(responses[0], ("a".to_owned(), "real_a".to_owned()));
    assert_eq!(responses[1].0, "b".to_owned());
    assert_structured_repair_payload(&responses[1].1, "forked_history_repair");
}

/// 孤儿 ToolResponse(call_id 不在 Assistant.tool_calls 里)被丢弃,不会污染输出。
#[test]
fn orphan_tool_response_with_unknown_call_id_is_dropped() {
    let mut msgs = vec![
        ChatMessage::user("q"),
        assistant_with_calls(&["a"]),
        tool_response("a", "real_a"),
        tool_response("z", "orphan_z"),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 3, "两条相邻 Tool 合并,孤儿 z 丢弃");
    let responses = responses_of(&msgs[2]);
    assert_eq!(
        responses,
        vec![("a".to_owned(), "real_a".to_owned())],
        "只保留 Assistant 认识的 call_id"
    );
}

/// Assistant.tool_calls 顺序为 (a, b) 但现有 Tool 顺序为 (b, a) →
/// bundled 输出重组为 (real_a, real_b),对齐 Anthropic tool_use 序。
#[test]
fn out_of_order_tool_responses_are_reordered_per_assistant_calls() {
    let mut msgs = vec![
        ChatMessage::user("q"),
        assistant_with_calls(&["a", "b"]),
        tool_response("b", "real_b"),
        tool_response("a", "real_a"),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 3);
    assert_eq!(
        responses_of(&msgs[2]),
        vec![
            ("a".to_owned(), "real_a".to_owned()),
            ("b".to_owned(), "real_b".to_owned()),
        ]
    );
}

/// 用户打断/继续输入时,完成的工具结果可能晚于新 UserQuery 落盘。
/// 出站请求必须把 result 搬回对应 Assistant 后,否则上游会看到孤儿 ToolResponse。
#[test]
fn late_tool_response_after_user_query_is_moved_back_to_tool_call() {
    let mut msgs = vec![
        ChatMessage::user("q1"),
        assistant_with_calls(&["a"]),
        ChatMessage::user("interrupt"),
        tool_response("a", "real_a"),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs[0].role, ChatRole::User);
    assert_eq!(msgs[1].role, ChatRole::Assistant);
    assert_eq!(msgs[2].role, ChatRole::Tool);
    assert_eq!(
        responses_of(&msgs[2]),
        vec![("a".to_owned(), "real_a".to_owned())]
    );
    assert_eq!(msgs[3].role, ChatRole::User);
}

/// 同一 call_id 连续两条真实 ToolResponse(重复持久化 / 手动重试等场景),
/// 后到的真实值应覆盖早到的真实值 — 保持与旧实现"后到 insert 覆盖"语义一致。
#[test]
fn real_tool_response_is_replaced_by_later_real_tool_response() {
    let mut msgs = vec![
        ChatMessage::user("q1"),
        assistant_with_calls(&["a"]),
        tool_response("a", "real_a_v1"),
        tool_response("a", "real_a_v2"),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[2].role, ChatRole::Tool);
    assert_eq!(
        responses_of(&msgs[2]),
        vec![("a".to_owned(), "real_a_v2".to_owned())],
        "同 call_id 多条真实 response,后到者胜出"
    );
}

/// placeholder 不能覆盖已存在的真实 result。
/// 该场景出现在:上轮补过 placeholder 作为占位 → 本轮着落真实结果 →
/// 又遇到同 call_id 的 placeholder(比如 fork 后拼接)。需保证真实不会被陯害。
#[test]
fn placeholder_does_not_overwrite_existing_real_response() {
    let mut msgs = vec![
        ChatMessage::user("q1"),
        assistant_with_calls(&["a"]),
        tool_response("a", "real_a"),
        tool_response("a", "(tool 执行结果未保留)"),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 3);
    assert_eq!(
        responses_of(&msgs[2]),
        vec![("a".to_owned(), "real_a".to_owned())],
        "placeholder 不能覆盖真实值"
    );
}

/// 已污染历史可能同时含 placeholder 和晚到的真实 result;真实 result 应覆盖占位。
#[test]
fn placeholder_is_replaced_by_late_real_tool_response() {
    let mut msgs = vec![
        ChatMessage::user("q1"),
        assistant_with_calls(&["a"]),
        tool_response("a", "(tool 执行结果未保留)"),
        ChatMessage::user("interrupt"),
        tool_response("a", "real_a"),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs[2].role, ChatRole::Tool);
    assert_eq!(
        responses_of(&msgs[2]),
        vec![("a".to_owned(), "real_a".to_owned())]
    );
    assert_eq!(msgs[3].role, ChatRole::User);
}

/// 多个 Assistant tool_calls 段都能独立被处理:每段 Assistant + Tool 不会互相影响。
#[test]
fn multiple_assistant_tool_call_groups_handled_independently() {
    let mut msgs = vec![
        ChatMessage::user("q1"),
        assistant_with_calls(&["a", "b"]),
        tool_response("a", "real_a"),
        tool_response("b", "real_b"),
        ChatMessage::user("q2"),
        assistant_with_calls(&["c"]),
        tool_response("c", "real_c"),
    ];
    repair_messages(&mut msgs);

    // 期望结果:user, asst(a,b), bundled(a,b), user, asst(c), bundled(c)
    assert_eq!(msgs.len(), 6);
    assert_eq!(msgs[2].role, ChatRole::Tool);
    assert_eq!(
        responses_of(&msgs[2]),
        vec![
            ("a".to_owned(), "real_a".to_owned()),
            ("b".to_owned(), "real_b".to_owned()),
        ]
    );
    assert_eq!(msgs[5].role, ChatRole::Tool);
    assert_eq!(
        responses_of(&msgs[5]),
        vec![("c".to_owned(), "real_c".to_owned())]
    );
}

/// 不含 tool_calls 的 Assistant message 不被动 — 不会付加多余 Tool。
#[test]
fn assistant_without_tool_calls_is_untouched() {
    let mut msgs = vec![
        ChatMessage::user("q"),
        ChatMessage::assistant("plain reply"),
    ];
    let before = msgs.len();
    repair_messages(&mut msgs);
    assert_eq!(msgs.len(), before);
    assert_eq!(msgs[1].role, ChatRole::Assistant);
    assert!(msgs[1].content.tool_calls().is_empty());
}

#[test]
fn accepted_repair_placeholder_is_authorized_by_full_tool_call_key() {
    let first_key = ToolCallKey::new("task-1", "assistant-1", "dup");
    let second_key = ToolCallKey::new("task-2", "assistant-2", "dup");
    let mut msgs = vec![
        ChatMessage::user("q1"),
        assistant_with_calls(&["dup"]),
        ChatMessage::user("q2"),
        assistant_with_calls(&["dup"]),
        tool_response("dup", "real_second"),
    ];
    let groups = vec![
        OutboundAssistantToolGroup {
            message_index: 1,
            tool_call_keys: vec![first_key.clone()],
        },
        OutboundAssistantToolGroup {
            message_index: 3,
            tool_call_keys: vec![second_key],
        },
    ];
    let repairs = vec![accepted_repair(first_key, RepairSource::ForkedHistory)];

    repair_tool_call_pairs_for_accepted_history_gaps(&mut msgs, &repairs, &groups)
        .expect("second_key has a real response, so repair must succeed");

    assert_eq!(msgs.len(), 6);
    assert_eq!(msgs[2].role, ChatRole::Tool);
    let first_responses = responses_of(&msgs[2]);
    assert_eq!(first_responses[0].0, "dup");
    assert_structured_repair_payload(&first_responses[0].1, "forked_history_repair");
    assert_eq!(msgs[5].role, ChatRole::Tool);
    assert_eq!(
        responses_of(&msgs[5]),
        vec![("dup".to_owned(), "real_second".to_owned())],
        "重复 call_id 的真实结果必须留在自己的 Assistant group 后"
    );
}

#[test]
fn unavailable_json_with_non_repair_reason_is_not_placeholder() {
    let real_unavailable = r#"{"status":"unavailable","reason":"service_down","note":"try later"}"#;
    assert!(!is_placeholder_tool_response_content(real_unavailable));
    assert!(!is_placeholder_tool_response_content(
        r#"{"status":"unavailable","reason":"forked_history_repair","note":"tool result was unavailable in repaired conversation history","extra":true}"#,
    ));
    assert!(is_placeholder_tool_response_content(
        &repair_placeholder_content(RepairSource::ForkedHistory)
    ));

    let mut msgs = vec![
        ChatMessage::user("q1"),
        assistant_with_calls(&["a"]),
        tool_response("a", real_unavailable),
        tool_response(
            "a",
            &repair_placeholder_content(RepairSource::ForkedHistory),
        ),
    ];
    repair_messages(&mut msgs);

    assert_eq!(msgs.len(), 3);
    assert_eq!(
        responses_of(&msgs[2]),
        vec![("a".to_owned(), real_unavailable.to_owned())],
        "真实 unavailable JSON 不能被 repair placeholder 覆盖"
    );
}
