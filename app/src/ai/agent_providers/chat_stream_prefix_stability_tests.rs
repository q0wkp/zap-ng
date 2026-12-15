// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::HashMap;
use std::sync::Arc;

use chrono::TimeZone;

use super::*;

fn shell_tool() -> api::message::tool_call::Tool {
    use api::message::tool_call::run_shell_command::WaitUntilCompleteValue;

    api::message::tool_call::Tool::RunShellCommand(api::message::tool_call::RunShellCommand {
        command: "ls".to_owned(),
        is_read_only: true,
        uses_pager: false,
        is_risky: false,
        citations: vec![],
        wait_until_complete_value: Some(WaitUntilCompleteValue::WaitUntilComplete(true)),
        risk_category: 0,
    })
}

fn context(cwd: &str, day: u32) -> Arc<[AIAgentContext]> {
    Arc::from(vec![
        AIAgentContext::Directory {
            pwd: Some(cwd.to_owned()),
            home_dir: None,
            are_file_symbols_indexed: false,
        },
        AIAgentContext::CurrentTime {
            current_time: chrono::Local
                .with_ymd_and_hms(2026, 1, day, 12, 0, 0)
                .unwrap(),
        },
    ])
}

fn user_input(query: &str, cwd: &str, day: u32) -> AIAgentInput {
    AIAgentInput::UserQuery {
        query: query.to_owned(),
        context: context(cwd, day),
        static_query_type: None,
        referenced_attachments: HashMap::new(),
        user_query_mode: UserQueryMode::Normal,
        running_command: None,
        intended_agent: None,
    }
}

fn tool_turn(task_id: &str, request_id: &str, call_id: &str, bytes: usize) -> Vec<api::Message> {
    vec![
        make_tool_call_message(task_id, request_id, call_id, shell_tool()),
        make_tool_call_result_message(
            task_id,
            request_id,
            call_id.to_owned(),
            format!(
                "{{\"status\":\"completed\",\"output\":\"{}\"}}",
                "x".repeat(bytes)
            ),
        ),
        make_agent_output_message(task_id, request_id, format!("done {call_id}")),
    ]
}

fn task(task_id: &str, messages: Vec<api::Message>) -> api::Task {
    api::Task {
        id: task_id.to_owned(),
        messages,
        dependencies: None,
        description: String::new(),
        summary: String::new(),
        server_data: String::new(),
    }
}

fn config() -> byop_compaction::CompactionConfig {
    byop_compaction::CompactionConfig {
        retain_ratio: 0.02,
        ..Default::default()
    }
}

fn params(input: Vec<AIAgentInput>, tasks: Vec<api::Task>) -> RequestParams {
    let mut params = RequestParams::new_for_test(input, tasks);
    params.compaction_config = Some(config());
    params.compaction_limit =
        byop_compaction::overflow::ModelLimit::for_model(200_000, 8_000, None);
    params
}

fn build(params: &RequestParams) -> ChatRequest {
    build_chat_request(
        params,
        false,
        AgentProviderApiType::OpenAi,
        attachment_caps::AttachmentCaps::default(),
        None,
    )
    .expect("request")
}

fn record_context(
    params: &RequestParams,
    state: &mut byop_compaction::state::CompactionState,
    after: Option<String>,
) {
    let text = runtime_context_text(params);
    state.record_runtime_context(after, text);
}

fn last_visible_id(
    messages: &[api::Message],
    state: &byop_compaction::state::CompactionState,
) -> Option<String> {
    let hidden = state.hidden_message_ids();
    messages
        .iter()
        .rev()
        .find(|message| !hidden.contains(&message.id))
        .map(|message| message.id.clone())
}

fn assert_starts_with(prev: &ChatRequest, next: &ChatRequest, label: &str) {
    let (prev_bytes, _) = flatten(&segments(prev));
    let (next_bytes, _) = flatten(&segments(next));
    assert!(
        next_bytes.starts_with(&prev_bytes),
        "{label}: the next request does not start with the previous one"
    );
}

/// The provider-visible request split into the pieces that must stay prefix-identical: the
/// system prompt, the tool definitions, then each message.
fn segments(request: &ChatRequest) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    if let Some(system) = &request.system {
        out.push(system.as_bytes().to_vec());
    }
    if let Some(tools) = &request.tools {
        out.push(serde_json::to_vec(tools).expect("tools"));
    }
    for message in &request.messages {
        out.push(serde_json::to_vec(message).expect("message"));
    }
    out
}

fn flatten(segments: &[Vec<u8>]) -> (Vec<u8>, Vec<usize>) {
    let mut bytes = Vec::new();
    let mut offsets = Vec::with_capacity(segments.len());
    for segment in segments {
        offsets.push(bytes.len());
        bytes.extend_from_slice(segment);
    }
    (bytes, offsets)
}

fn common_prefix_len(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

struct Measured {
    prev_len: usize,
    common: usize,
}

fn measure(prev: &ChatRequest, next: &ChatRequest) -> Measured {
    let (prev_bytes, _) = flatten(&segments(prev));
    let (next_bytes, _) = flatten(&segments(next));
    Measured {
        prev_len: prev_bytes.len(),
        common: common_prefix_len(&prev_bytes, &next_bytes),
    }
}

fn report(name: &str, prev: &ChatRequest, next: &ChatRequest) -> Measured {
    let measured = measure(prev, next);
    eprintln!(
        "[prefix] {name}: {}/{} bytes reusable ({:.1}%)",
        measured.common,
        measured.prev_len,
        100.0 * measured.common as f64 / measured.prev_len.max(1) as f64
    );
    measured
}

#[test]
fn prefix_share_over_the_script() {
    let mut messages: Vec<api::Message> = Vec::new();
    let mut state = byop_compaction::state::CompactionState::default();

    let request1 = {
        let mut p = params(
            vec![user_input("find the flaky test", "/repo", 1)],
            vec![task("task-1", messages.clone())],
        );
        record_context(&p, &mut state, None);
        p.compaction_state = Some(state.clone());
        build(&p)
    };
    messages.push(make_user_query_message(
        "task-1",
        "req-1",
        "find the flaky test".to_owned(),
        &[],
    ));
    messages.push(make_agent_output_message(
        "task-1",
        "req-1",
        "Looking.".to_owned(),
    ));
    messages.extend(tool_turn("task-1", "req-1", "call-1", 30_000));

    let after_request1 = messages.last().unwrap().id.clone();
    let request2 = {
        let mut p = params(
            vec![user_input("now run the suite", "/repo/tests", 2)],
            vec![task("task-1", messages.clone())],
        );
        record_context(&p, &mut state, Some(after_request1));
        p.compaction_state = Some(state.clone());
        build(&p)
    };
    messages.push(make_user_query_message(
        "task-1",
        "req-2",
        "now run the suite".to_owned(),
        &[],
    ));
    messages.push(make_agent_output_message(
        "task-1",
        "req-2",
        "Running.".to_owned(),
    ));
    messages.extend(tool_turn("task-1", "req-2", "call-2", 30_000));

    // A steering prompt: a user-role message appended while the agent works. It must only
    // extend the history, never rewrite the earlier prefix.
    let after_request2 = messages.last().unwrap().id.clone();
    let request3 = {
        let mut p = params(
            vec![user_input("steer: focus on the slow one", "/repo/tests", 3)],
            vec![task("task-1", messages.clone())],
        );
        record_context(&p, &mut state, Some(after_request2));
        p.compaction_state = Some(state.clone());
        build(&p)
    };
    messages.push(make_user_query_message(
        "task-1",
        "req-3",
        "steer: focus on the slow one".to_owned(),
        &[],
    ));
    messages.push(make_agent_output_message(
        "task-1",
        "req-3",
        "Narrowing.".to_owned(),
    ));

    let mut summary_params = params(
        vec![AIAgentInput::SummarizeConversation {
            prompt: None,
            context: context("/repo/tests", 4),
            overflow: false,
        }],
        vec![task("task-1", messages.clone())],
    );
    summary_params.compaction_state = Some(state.clone());
    let summary_request = build(&summary_params);
    let source = summary_source(&summary_params);
    assert!(!source.head_message_ids.is_empty());

    let summary_message =
        make_agent_output_message("task-1", "req-summary", "the summary".to_owned());
    let summary_message_id = summary_message.id.clone();
    messages.push(summary_message);
    state.push_completed(byop_compaction::state::CompletedCompaction {
        user_msg_id: source.head_message_ids[0].clone(),
        assistant_msg_id: summary_message_id,
        head_message_ids: source.head_message_ids.clone(),
        tail_start_id: None,
        summary_text: Some("the summary".to_owned()),
        auto: false,
        overflow: false,
    });
    let hidden = state.hidden_message_ids();
    state.prune_runtime_context(&hidden);

    let after_compaction = last_visible_id(&messages, &state);
    let request_after_compaction = {
        let mut p = params(
            vec![user_input("continue", "/repo/tests", 4)],
            vec![task("task-1", messages.clone())],
        );
        record_context(&p, &mut state, after_compaction);
        p.compaction_state = Some(state.clone());
        build(&p)
    };
    messages.push(make_user_query_message(
        "task-1",
        "req-4",
        "continue".to_owned(),
        &[],
    ));
    messages.push(make_agent_output_message(
        "task-1",
        "req-4",
        "Continuing.".to_owned(),
    ));

    let after_request4 = last_visible_id(&messages, &state);
    let request4 = {
        let mut p = params(
            vec![user_input("and the docs", "/repo/tests", 4)],
            vec![task("task-1", messages.clone())],
        );
        record_context(&p, &mut state, after_request4);
        p.compaction_state = Some(state.clone());
        build(&p)
    };

    let normal = [
        report("1->2", &request1, &request2),
        report("2->3", &request2, &request3),
        report("3->compacted", &request3, &request_after_compaction),
        report("compacted->4", &request_after_compaction, &request4),
    ];
    let shared: usize = normal.iter().map(|m| m.common).sum();
    let total: usize = normal.iter().map(|m| m.prev_len).sum();
    eprintln!(
        "[prefix] normal-request share: {shared}/{total} ({:.1}%)",
        100.0 * shared as f64 / total.max(1) as f64
    );
    let summary = report("3->summary", &request3, &summary_request);
    eprintln!(
        "[prefix] summary share: {}/{} ({:.1}%)",
        summary.common,
        summary.prev_len,
        100.0 * summary.common as f64 / summary.prev_len.max(1) as f64
    );

    // The system prompt and tool definitions carry no changing facts: no working directory,
    // date, shell, git state, install path, or year placeholder.
    let system = request1.system.as_deref().expect("system prompt");
    assert!(!system.contains("/repo"), "{system}");
    assert!(!system.contains("2026-01-01"), "{system}");
    let tools = serde_json::to_string(request1.tools.as_ref().expect("tools")).unwrap();
    assert!(!tools.contains("{{year}}"), "{tools}");
    assert!(!tools.contains("2026"), "{tools}");
    assert_eq!(request1.system, request3.system);
    assert_eq!(
        serde_json::to_string(&request1.tools).unwrap(),
        serde_json::to_string(&request3.tools).unwrap()
    );

    // The working-directory and date changes reach the model as appended context
    // snapshots after the history, not by rewriting the system prompt.
    let request2_bytes = flatten(&segments(&request2)).0;
    let request3_bytes = flatten(&segments(&request3)).0;
    assert!(
        String::from_utf8_lossy(&request2_bytes).contains("/repo/tests")
            && String::from_utf8_lossy(&request2_bytes).contains("2026-01-02")
    );
    assert!(String::from_utf8_lossy(&request3_bytes).contains("2026-01-03"));

    // Ordinary turns are append-only: every request starts with the previous one.
    assert_starts_with(&request1, &request2, "1->2");
    assert_starts_with(&request2, &request3, "2->3");
    assert_starts_with(&request_after_compaction, &request4, "compacted->4");

    // Right after a compaction, reuse ends exactly at the first shadowed message: the
    // baseline snapshot and the system prompt and tools are reused, then the checkpoint
    // replaces the first summarized user message.
    let previous = segments(&request3);
    let compacted = segments(&request_after_compaction);
    let first_difference = previous
        .iter()
        .zip(&compacted)
        .position(|(a, b)| a != b)
        .expect("the compacted request differs");
    assert_eq!(
        first_difference, 3,
        "system, tools and baseline snapshot are reused"
    );
    let (previous_bytes, offsets) = flatten(&previous);
    let compacted_bytes = flatten(&compacted).0;
    let expected = offsets[first_difference]
        + common_prefix_len(&previous[first_difference], &compacted[first_difference]);
    assert_eq!(
        common_prefix_len(&previous_bytes, &compacted_bytes),
        expected
    );
    assert!(
        String::from_utf8_lossy(&previous[first_difference]).contains("find the flaky test"),
        "the reused prefix must end at the first summarized message"
    );
    assert!(
        String::from_utf8_lossy(&compacted[first_difference])
            .contains(byop_compaction::prompt::CHECKPOINT_PREAMBLE),
        "the first summarized message must be replaced by the checkpoint"
    );

    // The summary request replays the conversation's own system prompt, tools and the
    // shadowed history byte for byte, then appends the instruction.
    let summary_segments = segments(&summary_request);
    assert!(
        summary_segments.len() > 3 + source.head_message_ids.len(),
        "the summary request lost the shadowed history"
    );
    for (index, segment) in summary_segments[..summary_segments.len() - 1]
        .iter()
        .enumerate()
    {
        assert_eq!(
            segment, &previous[index],
            "summary segment {index} does not replay the conversation"
        );
    }
    assert!(
        String::from_utf8_lossy(summary_segments.last().unwrap())
            .contains("You are now acting as a compaction engine")
    );
}

/// A conversation that runs an external agent for a while and then comes back to ZapNG's own
/// agent keeps every earlier request as a prefix of the later ones: the external turns are
/// appended to the same history and the prefix through them is reused.
#[test]
fn a_switch_to_an_external_agent_and_back_keeps_the_prefix() {
    let mut messages: Vec<api::Message> = Vec::new();
    let mut state = byop_compaction::state::CompactionState::default();

    let request1 = {
        let mut p = params(
            vec![user_input("find the flaky test", "/repo", 1)],
            vec![task("task-1", messages.clone())],
        );
        record_context(&p, &mut state, None);
        p.compaction_state = Some(state.clone());
        build(&p)
    };
    messages.push(make_user_query_message(
        "task-1",
        "req-1",
        "find the flaky test".to_owned(),
        &[],
    ));
    messages.push(make_agent_output_message(
        "task-1",
        "req-1",
        "Looking.".to_owned(),
    ));
    let after_request1 = messages.last().unwrap().id.clone();

    let request2 = {
        let mut p = params(
            vec![user_input("ask Claude Code next", "/repo", 1)],
            vec![task("task-1", messages.clone())],
        );
        record_context(&p, &mut state, Some(after_request1));
        p.compaction_state = Some(state.clone());
        build(&p)
    };
    messages.push(make_user_query_message(
        "task-1",
        "req-2",
        "ask Claude Code next".to_owned(),
        &[],
    ));
    messages.push(make_agent_output_message(
        "task-1",
        "req-claude",
        "Claude Code changed the test.".to_owned(),
    ));
    let after_claude = messages.last().unwrap().id.clone();

    // ZapNG's own agent is sent the next turn after the external agent ran. Its request
    // starts with the earlier requests and includes the external exchange.
    let request3 = {
        let mut p = params(
            vec![user_input("what changed?", "/repo", 1)],
            vec![task("task-1", messages.clone())],
        );
        record_context(&p, &mut state, Some(after_claude));
        p.compaction_state = Some(state.clone());
        build(&p)
    };

    assert_starts_with(&request1, &request2, "oz-1 -> oz-2");
    assert_starts_with(&request2, &request3, "oz-2 -> oz-after-external");
    let request3_text = String::from_utf8_lossy(&flatten(&segments(&request3)).0).into_owned();
    assert!(
        request3_text.contains("Claude Code changed the test."),
        "the external turn did not reach ZapNG's request builder"
    );
}
