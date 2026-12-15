// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::test_util::ai_agent_tasks::{
    create_api_subtask, create_api_task, create_message, create_subagent_tool_call_message,
};

/// 构造一条带 `request_id` 的 UserQuery message。
fn user_query_msg(id: &str, task_id: &str, request_id: &str, query: &str) -> api::Message {
    api::Message {
        fetched_memories: vec![],
        id: id.to_string(),
        task_id: task_id.to_string(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(api::message::Message::UserQuery(api::message::UserQuery {
            query: query.to_string(),
            ..Default::default()
        })),
        request_id: request_id.to_string(),
        timestamp: None,
    }
}

/// 复刻 Issue #94 的 01.json / 02.json 场景:用户只发过一句话,但在 LRC CLI
/// subagent 派生后,这句 UserQuery 同时存在于 root task 与 subtask。
///
/// - root: [UserQuery, AgentOutput, Subagent ToolCall→subtask]
/// - subtask: [UserQuery(同 request_id+query 的副本), AgentOutput]
fn issue_94_tasks() -> (api::Task, api::Task) {
    const REQ: &str = "req-1";
    const QUERY: &str = "帮我在这个服务器上搭建一个dns(doh)分流服务";
    let root = create_api_task(
        "root",
        vec![
            user_query_msg("m1", "root", REQ, QUERY),
            create_message("m2", "root"),
            create_subagent_tool_call_message("m3", "root", "sub-1", None),
        ],
    );
    let subtask = create_api_subtask(
        "sub-1",
        "root",
        vec![
            user_query_msg("s1", "sub-1", REQ, QUERY),
            create_message("s2", "sub-1"),
        ],
    );
    (root, subtask)
}

fn count_user_queries(msgs: &[&api::Message]) -> usize {
    msgs.iter()
        .filter(|m| matches!(&m.message, Some(api::message::Message::UserQuery(_))))
        .count()
}

fn message_ids(msgs: &[&api::Message]) -> Vec<String> {
    msgs.iter().map(|m| m.id.clone()).collect()
}

/// 复现:旧实现 `params.tasks.iter().flat_map(|t| t.messages.iter())` 朴素拼接 ——
/// (1) UserQuery 重复出现两次;(2) 结果随 task 输入顺序变化(`compute_active_tasks`
/// 用 HashMap::into_values 收集,顺序不确定)。
#[test]
fn naive_flat_map_reproduces_issue_94() {
    let (root, subtask) = issue_94_tasks();

    let naive = |tasks: &[api::Task]| -> Vec<String> {
        tasks
            .iter()
            .flat_map(|t| t.messages.iter())
            .map(|m| m.id.clone())
            .collect()
    };

    let root_first = naive(&[root.clone(), subtask.clone()]);
    let subtask_first = naive(&[subtask.clone(), root.clone()]);

    // (1) UserQuery 被拼了两次。
    let root_first_refs: Vec<&api::Message> = [&root, &subtask]
        .iter()
        .flat_map(|t| t.messages.iter())
        .collect();
    assert_eq!(
        count_user_queries(&root_first_refs),
        2,
        "朴素拼接会让同一条 user query 出现两次 —— 这正是 Issue #94 的 bug"
    );

    // (2) 顺序随输入 task 顺序漂移 —— subtask 在前时历史 user(m1)被甩到末尾。
    assert_ne!(
        root_first, subtask_first,
        "朴素拼接结果依赖 task 顺序,非确定性"
    );
    assert_eq!(
        subtask_first.last().map(String::as_str),
        Some("m3"),
        "subtask 排前时 root 的消息整体后移"
    );
    assert!(
        subtask_first.iter().position(|id| id == "s1").unwrap()
            < subtask_first.iter().position(|id| id == "m1").unwrap(),
        "subtask 的 UserQuery 副本(s1)排到了 root 原件(m1)之前"
    );
}

/// 修复验证:`collect_linearized_task_messages` 输出与 task 输入顺序无关,
/// UserQuery 去重后只剩一条,且整体为 root→subtask 的 DFS 线性序。
#[test]
fn linearized_collection_is_deterministic_and_deduped() {
    let (root, subtask) = issue_94_tasks();

    let root_first = vec![root.clone(), subtask.clone()];
    let subtask_first = vec![subtask.clone(), root.clone()];

    let a = collect_linearized_task_messages(&root_first);
    let b = collect_linearized_task_messages(&subtask_first);

    // 与输入顺序无关。
    assert_eq!(
        message_ids(&a),
        message_ids(&b),
        "结果必须与 params.tasks 的输入顺序无关"
    );

    // UserQuery 去重:LRC 复制出的 subtask 副本(s1)被丢弃。
    assert_eq!(
        count_user_queries(&a),
        1,
        "重复的 UserQuery 必须被去重为一条"
    );

    // DFS 线性序:root 的消息在前,遇到 Subagent ToolCall 下钻 subtask。
    // s1 被去重,故期望 [m1, m2, m3, s2]。
    assert_eq!(message_ids(&a), vec!["m1", "m2", "m3", "s2"]);

    // 保留下来的那条 user query 是 root 原件,排在序列开头。
    assert_eq!(a.first().map(|m| m.id.as_str()), Some("m1"));
}

/// 普通单 task 对话(无 subagent)不受影响:消息原样、原序返回。
#[test]
fn single_task_conversation_unchanged() {
    let root = create_api_task(
        "root",
        vec![
            user_query_msg("m1", "root", "req-1", "你好"),
            create_message("m2", "root"),
        ],
    );
    let out = collect_linearized_task_messages(std::slice::from_ref(&root));
    assert_eq!(message_ids(&out), vec!["m1", "m2"]);
}

/// 不同用户轮次即使 query 文本相同,只要 `request_id` 不同就不会被误删。
#[test]
fn distinct_turns_with_same_text_are_kept() {
    let root = create_api_task(
        "root",
        vec![
            user_query_msg("m1", "root", "req-1", "继续"),
            create_message("m2", "root"),
            user_query_msg("m3", "root", "req-2", "继续"),
        ],
    );
    let out = collect_linearized_task_messages(std::slice::from_ref(&root));
    assert_eq!(
        count_user_queries(&out),
        2,
        "request_id 不同的两轮 user 消息都要保留"
    );
    assert_eq!(message_ids(&out), vec!["m1", "m2", "m3"]);
}
