// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ai::agent::action_result::{AIAgentActionResultType, RequestCommandOutputResult};
use ai_types::{AIAgentActionId, TaskId};

use super::*;
use crate::ai::byop_compaction::state::{CompactionState, CompletedCompaction};
use crate::ai::byop_readiness::{
    PendingByopToolResultsError, RepairRecord, RepairState, ToolCallKey, ToolCallRef,
    blocked_byop_request_message,
};

fn kind() -> RedactedToolKind {
    RedactedToolKind::new("shell")
}

fn assistant_calls(task_id: &str, assistant_id: &str, call_ids: &[&str]) -> ProjectionItem {
    ProjectionItem::assistant_tool_calls(
        task_id,
        assistant_id,
        call_ids
            .iter()
            .map(|call_id| ProjectedToolCall::new(task_id, assistant_id, *call_id, kind()))
            .collect(),
    )
}

fn result(
    task_id: &str,
    message_id: &str,
    assistant_id: Option<&str>,
    call_id: &str,
    source: ToolResultSource,
) -> ProjectionItem {
    ProjectionItem::tool_result(ProjectedToolResult::new(
        task_id,
        message_id,
        assistant_id.map(str::to_owned),
        call_id,
        kind(),
        source,
        TerminalResultKind::Real,
    ))
}

fn assert_blocked_category(projection: Vec<ProjectionItem>, category: &str) {
    let error = validate_serializer_readiness_projection(projection).unwrap_err();
    assert!(
        error.to_string().contains(&blocked_byop_request_message()),
        "error should use blocked-request copy for {category}: {error}"
    );
}

fn shell_tool() -> api::message::tool_call::Tool {
    use api::message::tool_call::run_shell_command::WaitUntilCompleteValue;

    api::message::tool_call::Tool::RunShellCommand(api::message::tool_call::RunShellCommand {
        command: "echo hi".to_owned(),
        is_read_only: true,
        uses_pager: false,
        is_risky: false,
        citations: vec![],
        wait_until_complete_value: Some(WaitUntilCompleteValue::WaitUntilComplete(true)),
        risk_category: 0,
    })
}

fn subagent_tool() -> api::message::tool_call::Tool {
    api::message::tool_call::Tool::Subagent(api::message::tool_call::Subagent {
        task_id: "subtask-1".to_owned(),
        payload: String::new(),
        metadata: Some(api::message::tool_call::subagent::Metadata::Cli(
            api::message::tool_call::subagent::CliSubagent {
                command_id: "command-1".to_owned(),
            },
        )),
    })
}

fn task_with_messages(messages: Vec<api::Message>) -> api::Task {
    api::Task {
        id: "task-1".to_owned(),
        messages,
        dependencies: None,
        description: String::new(),
        summary: String::new(),
        server_data: String::new(),
    }
}

fn user_query_input(query: &str) -> AIAgentInput {
    AIAgentInput::UserQuery {
        query: query.to_owned(),
        context: Arc::<[AIAgentContext]>::from([]),
        static_query_type: None,
        referenced_attachments: HashMap::new(),
        user_query_mode: UserQueryMode::default(),
        running_command: None,
        intended_agent: None,
    }
}

fn demo_skill(scope: ai::skills::SkillScope) -> ai::skills::ParsedSkill {
    ai::skills::ParsedSkill {
        path: warp_util::local_or_remote_path::LocalOrRemotePath::Local(std::path::PathBuf::from(
            "/repo/.agents/skills/demo/SKILL.md",
        )),
        name: "demo".to_owned(),
        description: "A demo skill.".to_owned(),
        content: "Run scripts/check.sh and report.".to_owned(),
        line_range: None,
        provider: ai::skills::SkillProvider::Agents,
        scope,
    }
}

fn invoke_skill_input(skill: ai::skills::ParsedSkill, query: Option<&str>) -> AIAgentInput {
    AIAgentInput::InvokeSkill {
        context: Arc::<[AIAgentContext]>::from([]),
        skill,
        user_query: query.map(|query| crate::ai::agent::InvokeSkillUserQuery {
            query: query.to_owned(),
            referenced_attachments: HashMap::new(),
        }),
    }
}

fn user_texts(request: &ChatRequest) -> Vec<String> {
    request
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::User)
        .filter_map(|message| message.content.first_text().map(str::to_owned))
        .collect()
}

#[test]
fn skill_invocation_is_replayed_from_history_with_the_live_text() {
    let skill = demo_skill(ai::skills::SkillScope::Project);

    // The request that carries the invocation.
    let live = build_openai_request(&request_params(
        vec![],
        vec![invoke_skill_input(skill.clone(), Some("only the tests"))],
    ))
    .unwrap();
    let live_texts = user_texts(&live);
    let [live_text] = live_texts.as_slice() else {
        panic!("expected one user message, got {live_texts:?}");
    };
    assert!(live_text.contains("skill \"demo\""));
    assert!(live_text.contains("Run scripts/check.sh and report."));
    assert!(live_text.contains("/repo/.agents/skills/demo/SKILL.md"));
    assert!(live_text.ends_with("Further user instructions: only the tests"));

    // A later request of the same run: the invocation is in the task's history now, and
    // the input is something else.
    let persisted = make_invoke_skill_message("task-1", "req-1", &skill, Some("only the tests"));
    let answer = make_agent_output_message("task-1", "req-1", "Done.".to_owned());
    let later = build_openai_request(&request_params(
        vec![persisted, answer],
        vec![user_query_input("and the docs?")],
    ))
    .unwrap();
    assert_eq!(
        user_texts(&later),
        [live_text.clone(), "and the docs?".to_owned()]
    );
}

#[test]
fn skill_invocation_names_no_file_for_a_bundled_skill() {
    let bundled = api::Skill::from(demo_skill(ai::skills::SkillScope::Bundled));
    let text = render_skill_invocation(Some(&bundled), None);
    assert!(text.contains("Run scripts/check.sh and report."));
    assert!(!text.contains("SKILL.md"));
    assert!(!text.contains("Further user instructions"));

    let project = api::Skill::from(demo_skill(ai::skills::SkillScope::Project));
    assert_eq!(
        skill_file_path(&project),
        Some("/repo/.agents/skills/demo/SKILL.md")
    );
    assert_eq!(skill_file_path(&bundled), None);
}

#[test]
fn persisted_skill_invocation_is_a_user_turn_for_readiness() {
    let skill = demo_skill(ai::skills::SkillScope::Project);
    let persisted = make_invoke_skill_message("task-1", "req-1", &skill, None);
    let answer = make_agent_output_message("task-1", "req-1", "Done.".to_owned());
    let params = request_params(vec![persisted, answer], vec![user_query_input("next")]);

    let report = classify_byop_controller_readiness(&params);

    assert!(matches!(report.state, ReadinessState::Ready));
}

fn cancelled_action_result_input(call_id: &str) -> AIAgentInput {
    AIAgentInput::ActionResult {
        result: AIAgentActionResult {
            id: AIAgentActionId::from(call_id.to_owned()),
            task_id: TaskId::new("task-1".to_owned()),
            result: AIAgentActionResultType::RequestCommandOutput(
                RequestCommandOutputResult::CancelledBeforeExecution,
            ),
        },
        context: Arc::<[AIAgentContext]>::from([]),
    }
}

fn request_params(messages: Vec<api::Message>, input: Vec<AIAgentInput>) -> RequestParams {
    RequestParams::new_for_test(input, vec![task_with_messages(messages)])
}

fn request_params_with_repair(
    messages: Vec<api::Message>,
    input: Vec<AIAgentInput>,
    repair_state: RepairState,
) -> RequestParams {
    let mut params = request_params(messages, input);
    params.byop_repair_state = RepairStateStatus::Valid(repair_state);
    params
}

fn build_openai_request(params: &RequestParams) -> Result<ChatRequest, ConvertToAPITypeError> {
    build_chat_request(
        params,
        false,
        AgentProviderApiType::OpenAi,
        attachment_caps::AttachmentCaps::default(),
        None,
    )
}

fn assert_request_has_no_repair_placeholder(request: &ChatRequest) {
    assert!(
        !request.messages.iter().any(|message| {
            message
                .content
                .tool_responses()
                .iter()
                .any(|response| is_placeholder_tool_response_content(&response.content))
        }),
        "normal request body must not emit placeholder tool results"
    );
}

fn tool_response_contents(request: &ChatRequest, call_id: &str) -> Vec<String> {
    request
        .messages
        .iter()
        .flat_map(|message| message.content.tool_responses())
        .filter(|response| response.call_id == call_id)
        .map(|response| response.content.clone())
        .collect()
}

fn assert_build_request_blocked(params: RequestParams, category: &str) {
    let error = build_openai_request(&params).unwrap_err();
    assert!(
        error.to_string().contains(&blocked_byop_request_message()),
        "error should use blocked-request copy for {category}: {error}"
    );
}

#[test]
fn placeholder_then_cancellation_regression_blocks_waits_or_sends_real_cancellation() {
    let user_message = make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]);
    let tool_call_message = make_tool_call_message("task-1", "req-1", "call-1", shell_tool());
    let assistant_message_id = tool_call_message.id.clone();

    assert_build_request_blocked(
        request_params(
            vec![user_message.clone(), tool_call_message.clone()],
            vec![user_query_input("continue")],
        ),
        "MissingResultWithoutRepairSource",
    );

    let pending_report = classify_byop_controller_readiness_with_live_tool_calls(
        &request_params(
            vec![user_message.clone(), tool_call_message.clone()],
            vec![user_query_input("continue")],
        ),
        vec![LiveToolCall::new(
            ToolCallRef::new(
                ToolCallKey::new("task-1", assistant_message_id, "call-1"),
                kind(),
            ),
            LiveToolCallState::Running,
        )],
    );
    assert!(matches!(
        pending_report.state,
        ReadinessState::PendingToolResults { ref tool_calls }
            if tool_calls.len() == 1 && tool_calls[0].key.tool_call_id == "call-1"
    ));
    let ReadinessState::PendingToolResults { tool_calls } = pending_report.state else {
        panic!("expected pending tool results");
    };
    let pending_error = PendingByopToolResultsError::new(tool_calls.len());
    assert_eq!(
        pending_error.category(),
        ReadinessCategory::PendingToolResults
    );
    assert_eq!(pending_error.tool_call_count(), 1);
    assert!(
        !pending_error
            .to_string()
            .contains(&blocked_byop_request_message()),
        "pending wait must remain distinct from blocked user-facing errors"
    );

    let request = build_openai_request(&request_params(
        vec![user_message, tool_call_message],
        vec![
            cancelled_action_result_input("call-1"),
            user_query_input("continue"),
        ],
    ))
    .expect("current cancellation result should serialize as a real tool result");
    let errors = strict_chat_completions_ordering_errors(&request.messages);
    assert!(
        errors.is_empty(),
        "request body ordering errors: {errors:?}"
    );
    assert_request_has_no_repair_placeholder(&request);

    let contents = tool_response_contents(&request, "call-1");
    assert_eq!(contents.len(), 1);
    assert!(
        contents[0].to_ascii_lowercase().contains("cancel"),
        "expected real cancellation content, got {}",
        contents[0]
    );
}

/// issue #147 / #222 回归:用户在工具执行中打断 AI,被打断的 tool call 因 cancel
/// 竞态 / future 被 drop 而从未产生结果,留下"有 tool_call 无 tool_result"的孤立缺口。
/// 此前 readiness 判为 MissingResultWithoutRepairSource 永久阻断对话。修复后,controller
/// preflight 会为这种缺口合成一条 cancellation 占位 ToolCallResult(server_message_data 携带
/// {"status":"cancelled",...},result oneof 留 None)落地历史。本测试验证该合成 message 一旦
/// 进入历史,readiness 即转为 Ready 且请求可正常 serialize,对话不再卡死。
#[test]
fn synthesized_cancellation_result_unblocks_interrupted_tool_call() {
    let tool_call_message = make_tool_call_message("task-1", "req-1", "call-1", shell_tool());

    // 缺口存在时必须阻断(回归前的卡死场景)。
    assert_build_request_blocked(
        request_params(
            vec![tool_call_message.clone()],
            vec![user_query_input("continue")],
        ),
        "MissingResultWithoutRepairSource",
    );

    // 合成 cancellation message 落地历史后,缺口被填补 → Ready。
    let synthesized = make_tool_call_result_message(
        "task-1",
        "req-1",
        "call-1".to_owned(),
        serde_json::json!({
            "status": "cancelled",
            "reason": "interrupted_by_user",
        })
        .to_string(),
    );
    let params = request_params(
        vec![tool_call_message, synthesized],
        vec![user_query_input("continue")],
    );
    assert!(matches!(
        classify_byop_controller_readiness(&params).state,
        ReadinessState::Ready
    ));
    let request = build_openai_request(&params)
        .expect("synthesized cancellation should let the request serialize");
    let contents = tool_response_contents(&request, "call-1");
    assert_eq!(contents.len(), 1);
    assert!(
        contents[0].to_ascii_lowercase().contains("cancel"),
        "expected cancellation content, got {}",
        contents[0]
    );
}

#[test]
fn controller_readiness_requires_cancellation_commit_before_user_boundary() {
    let tool_call_message = make_tool_call_message("task-1", "req-1", "call-1", shell_tool());
    let params = request_params(
        vec![tool_call_message],
        vec![
            cancelled_action_result_input("call-1"),
            user_query_input("continue"),
        ],
    );

    let report = classify_byop_controller_readiness(&params);

    assert!(matches!(
        report.state,
        ReadinessState::NeedsCancellationCommit { ref tool_calls }
            if tool_calls.len() == 1
                && tool_calls[0].key.tool_call_id == "call-1"
    ));
}

#[test]
fn controller_readiness_ignores_duplicate_current_cancellation_after_persistence() {
    let tool_call_message = make_tool_call_message("task-1", "req-1", "call-1", shell_tool());
    let tool_result_message = make_tool_call_result_message(
        "task-1",
        "req-1",
        "call-1".to_owned(),
        r#"{"status":"cancelled"}"#.to_owned(),
    );
    let params = request_params(
        vec![tool_call_message, tool_result_message],
        vec![
            cancelled_action_result_input("call-1"),
            user_query_input("continue"),
        ],
    );

    let report = classify_byop_controller_readiness(&params);

    assert!(matches!(report.state, ReadinessState::Ready));
}

#[test]
fn controller_readiness_accepts_committed_local_interception_results() {
    let carrier = make_tool_call_carrier_message("task-1", "req-1", "call-1", "todowrite", "{}");
    let local_result = make_tool_call_result_message(
        "task-1",
        "req-1",
        "call-1".to_owned(),
        r#"{"_byop_intercepted":true,"status":"ok"}"#.to_owned(),
    );
    let invalid_arguments_result = make_tool_call_result_message(
        "task-1",
        "req-1",
        "call-2".to_owned(),
        r#"{"error":"invalid_arguments","tool":"dummy"}"#.to_owned(),
    );
    let invalid_arguments_carrier =
        make_tool_call_carrier_message("task-1", "req-1", "call-2", "dummy", "{}");
    let params = request_params(
        vec![
            carrier,
            local_result,
            invalid_arguments_carrier,
            invalid_arguments_result,
        ],
        vec![],
    );

    let report = classify_byop_controller_readiness(&params);

    assert!(matches!(report.state, ReadinessState::Ready));
}

#[test]
fn controller_readiness_blocks_unreadable_local_interception_payload() {
    let carrier = make_tool_call_carrier_message("task-1", "req-1", "call-1", "todowrite", "{}");
    let unreadable_result = make_tool_call_result_message(
        "task-1",
        "req-1",
        "call-1".to_owned(),
        r#"{"_byop_intercepted":true,"status":"ok""#.to_owned(),
    );
    let params = request_params(vec![carrier, unreadable_result], vec![]);

    let report = classify_byop_controller_readiness(&params);

    assert!(matches!(
        report.state,
        ReadinessState::MissingResultWithoutRepairSource {
            reason: crate::ai::byop_readiness::MissingResultReason::UnreadableLocalInterception,
            ..
        }
    ));
}

#[test]
fn controller_readiness_reports_pending_live_action() {
    let tool_call_message = make_tool_call_message("task-1", "req-1", "call-1", shell_tool());
    let assistant_message_id = tool_call_message.id.clone();
    let params = request_params(vec![tool_call_message], vec![]);

    let report = classify_byop_controller_readiness_with_live_tool_calls(
        &params,
        vec![LiveToolCall::new(
            ToolCallRef::new(
                ToolCallKey::new("task-1", assistant_message_id, "call-1"),
                kind(),
            ),
            LiveToolCallState::Running,
        )],
    );

    assert!(matches!(
        report.state,
        ReadinessState::PendingToolResults { ref tool_calls }
            if tool_calls.len() == 1 && tool_calls[0].key.tool_call_id == "call-1"
    ));
}

#[test]
fn normal_flow_missing_result_blocks_before_placeholder_repair() {
    assert_blocked_category(
        vec![assistant_calls("task-1", "assistant-1", &["call-1"])],
        "MissingResultWithoutRepairSource",
    );
}

#[test]
fn duplicate_orphan_and_out_of_order_results_block_serialization() {
    assert_blocked_category(
        vec![
            assistant_calls("task-1", "assistant-1", &["call-1"]),
            result(
                "task-1",
                "result-1",
                Some("assistant-1"),
                "call-1",
                ToolResultSource::PersistedHistory,
            ),
            result(
                "task-1",
                "result-2",
                Some("assistant-1"),
                "call-1",
                ToolResultSource::PersistedHistory,
            ),
        ],
        "DuplicateToolResults",
    );
    assert_blocked_category(
        vec![result(
            "task-1",
            "result-1",
            Some("assistant-missing"),
            "call-1",
            ToolResultSource::PersistedHistory,
        )],
        "OrphanToolResult",
    );
    assert_blocked_category(
        vec![
            assistant_calls("task-1", "assistant-1", &["call-1"]),
            ProjectionItem::user_boundary("task-1", "user-2"),
            result(
                "task-1",
                "result-1",
                Some("assistant-1"),
                "call-1",
                ToolResultSource::PersistedHistory,
            ),
        ],
        "OutOfOrderToolResult",
    );
}

#[test]
fn visible_boundaries_block_pending_tool_groups_but_filtered_messages_do_not() {
    assert_blocked_category(
        vec![
            assistant_calls("task-1", "assistant-1", &["call-1"]),
            ProjectionItem::other_boundary("task-1", "visible-other"),
        ],
        "MissingResultWithoutRepairSource",
    );

    let report = validate_serializer_readiness_projection(vec![
        assistant_calls("task-1", "assistant-1", &["call-1"]),
        result(
            "task-1",
            "result-1",
            Some("assistant-1"),
            "call-1",
            ToolResultSource::PersistedHistory,
        ),
    ])
    .expect("filtered-out messages should not affect readiness");
    assert_eq!(report.state, ReadinessState::Ready);
}

#[test]
fn current_input_action_result_satisfies_serializer_readiness() {
    let report = validate_serializer_readiness_projection(vec![
        assistant_calls("task-1", "assistant-1", &["call-1"]),
        result(
            "task-1",
            "current_input:0:call-1",
            None,
            "call-1",
            ToolResultSource::CurrentInput,
        ),
    ])
    .expect("current input result should satisfy a visible tool call");
    assert_eq!(report.state, ReadinessState::Ready);
}

#[test]
fn accepted_history_repair_is_sendable_but_distinct_from_ready() {
    let repair = RepairRecord::new(
        RepairSource::ForkedHistory,
        ToolCallKey::new("task-1", "assistant-1", "call-1"),
    );
    let report = validate_serializer_readiness_projection_with_repair_state(
        vec![assistant_calls("task-1", "assistant-1", &["call-1"])],
        &RepairStateStatus::Valid(RepairState::new(vec![repair.clone()])),
        &ReadinessDiagnosticContext::new(
            "test-conversation",
            "test-attempt",
            ReadinessTriggerLayer::SerializerValidation,
        ),
    )
    .expect("accepted repair should be sendable");

    assert_eq!(
        report.state,
        ReadinessState::AcceptedHistoryRepair {
            repairs: vec![AcceptedRepair {
                record: repair,
                tool_call: ToolCallRef::new(
                    ToolCallKey::new("task-1", "assistant-1", "call-1"),
                    kind(),
                ),
            }],
        }
    );
}

#[test]
fn invalid_repair_sidecar_does_not_block_ready_projection() {
    let report = validate_serializer_readiness_projection_with_repair_state(
        vec![
            assistant_calls("task-1", "assistant-1", &["call-1"]),
            result(
                "task-1",
                "result-1",
                Some("assistant-1"),
                "call-1",
                ToolResultSource::PersistedHistory,
            ),
        ],
        &RepairStateStatus::from_sidecar_json(Some("{not valid json".to_owned())),
        &ReadinessDiagnosticContext::new(
            "test-conversation",
            "test-attempt",
            ReadinessTriggerLayer::SerializerValidation,
        ),
    )
    .expect("valid real results should not need repair authorization");

    assert_eq!(report.state, ReadinessState::Ready);
}

fn make_tool_call(call_id: &str) -> ToolCall {
    ToolCall {
        call_id: call_id.to_owned(),
        fn_name: "dummy".to_owned(),
        fn_arguments: serde_json::json!({}),
        thought_signatures: None,
    }
}

fn assistant_with_calls(call_ids: &[&str]) -> ChatMessage {
    ChatMessage::from(
        call_ids
            .iter()
            .map(|call_id| make_tool_call(call_id))
            .collect::<Vec<_>>(),
    )
}

fn tool_response(call_id: &str) -> ChatMessage {
    ChatMessage::from(ToolResponse::new(call_id.to_owned(), "{}".to_owned()))
}

fn strict_chat_completions_ordering_errors(messages: &[ChatMessage]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut pending_call_ids: Vec<String> = Vec::new();
    let mut seen_tool_results: HashSet<String> = HashSet::new();

    for (idx, msg) in messages.iter().enumerate() {
        if !pending_call_ids.is_empty() && msg.role != ChatRole::Tool {
            errors.push(format!(
                "message {idx} role {:?} appeared before pending tool responses {:?}",
                msg.role, pending_call_ids
            ));
        }

        if msg.role == ChatRole::Assistant {
            let tool_call_ids: Vec<String> = msg
                .content
                .tool_calls()
                .iter()
                .map(|tool_call| tool_call.call_id.clone())
                .collect();
            if !tool_call_ids.is_empty() {
                pending_call_ids = tool_call_ids;
            }
        } else if msg.role == ChatRole::Tool {
            let responses = msg.content.tool_responses();
            if pending_call_ids.is_empty() {
                errors.push(format!("message {idx} is an orphan tool response"));
            }
            for response in responses {
                if !seen_tool_results.insert(response.call_id.clone()) {
                    errors.push(format!("duplicate tool result id {}", response.call_id));
                }
                match pending_call_ids.first() {
                    Some(expected_call_id) if expected_call_id == &response.call_id => {
                        pending_call_ids.remove(0);
                    }
                    Some(expected_call_id) => {
                        if let Some(pos) = pending_call_ids
                            .iter()
                            .position(|call_id| call_id == &response.call_id)
                        {
                            errors.push(format!(
                                "out-of-order tool result id {} expected {}",
                                response.call_id, expected_call_id
                            ));
                            pending_call_ids.remove(pos);
                        } else {
                            errors.push(format!("orphan tool result id {}", response.call_id));
                        }
                    }
                    None => {
                        errors.push(format!("orphan tool result id {}", response.call_id));
                    }
                }
            }
        }
    }

    if !pending_call_ids.is_empty() {
        errors.push(format!(
            "request ended with pending tool responses {:?}",
            pending_call_ids
        ));
    }

    errors
}

#[test]
fn strict_request_body_checker_accepts_ordered_tool_responses() {
    let messages = vec![
        ChatMessage::user("hi"),
        assistant_with_calls(&["a", "b"]),
        tool_response("a"),
        tool_response("b"),
        ChatMessage::user("continue"),
    ];

    assert!(strict_chat_completions_ordering_errors(&messages).is_empty());
}

#[test]
fn strict_request_body_checker_rejects_orphans_duplicates_and_early_boundaries() {
    let orphan = vec![ChatMessage::user("hi"), tool_response("a")];
    assert!(
        strict_chat_completions_ordering_errors(&orphan)
            .iter()
            .any(|error| error.contains("orphan"))
    );

    let duplicate = vec![
        ChatMessage::user("hi"),
        assistant_with_calls(&["a"]),
        tool_response("a"),
        tool_response("a"),
    ];
    assert!(
        strict_chat_completions_ordering_errors(&duplicate)
            .iter()
            .any(|error| error.contains("duplicate"))
    );

    let early_boundary = vec![
        ChatMessage::user("hi"),
        assistant_with_calls(&["a"]),
        ChatMessage::user("too soon"),
        tool_response("a"),
    ];
    assert!(
        strict_chat_completions_ordering_errors(&early_boundary)
            .iter()
            .any(|error| error.contains("before pending"))
    );

    let out_of_order = vec![
        ChatMessage::user("hi"),
        assistant_with_calls(&["a", "b"]),
        tool_response("b"),
        tool_response("a"),
    ];
    assert!(
        strict_chat_completions_ordering_errors(&out_of_order)
            .iter()
            .any(|error| error.contains("out-of-order"))
    );
}

#[test]
fn build_chat_request_body_rejects_missing_duplicate_orphan_and_out_of_order_history() {
    assert_build_request_blocked(
        request_params(
            vec![
                make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]),
                make_tool_call_message("task-1", "req-1", "call-1", shell_tool()),
            ],
            vec![],
        ),
        "MissingResultWithoutRepairSource",
    );

    assert_build_request_blocked(
        request_params(
            vec![
                make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]),
                make_tool_call_message("task-1", "req-1", "call-1", shell_tool()),
                make_tool_call_result_message(
                    "task-1",
                    "req-1",
                    "call-1".to_owned(),
                    r#"{"status":"ok"}"#.to_owned(),
                ),
                make_tool_call_result_message(
                    "task-1",
                    "req-1",
                    "call-1".to_owned(),
                    r#"{"status":"ok-again"}"#.to_owned(),
                ),
            ],
            vec![],
        ),
        "DuplicateToolResults",
    );

    assert_build_request_blocked(
        request_params(
            vec![
                make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]),
                make_tool_call_result_message(
                    "task-1",
                    "req-1",
                    "call-1".to_owned(),
                    r#"{"status":"orphan"}"#.to_owned(),
                ),
            ],
            vec![],
        ),
        "OrphanToolResult",
    );

    assert_build_request_blocked(
        request_params(
            vec![
                make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]),
                make_tool_call_message("task-1", "req-1", "call-1", shell_tool()),
                make_user_query_message("task-1", "req-2", "too soon".to_owned(), &[]),
                make_tool_call_result_message(
                    "task-1",
                    "req-2",
                    "call-1".to_owned(),
                    r#"{"status":"late"}"#.to_owned(),
                ),
            ],
            vec![],
        ),
        "OutOfOrderToolResult",
    );
}

#[test]
fn build_chat_request_body_accepts_current_input_tool_result() {
    let params = request_params(
        vec![
            make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]),
            make_tool_call_message("task-1", "req-1", "call-1", shell_tool()),
        ],
        vec![
            cancelled_action_result_input("call-1"),
            user_query_input("continue"),
        ],
    );

    let request = build_openai_request(&params).expect("current input result should serialize");
    let errors = strict_chat_completions_ordering_errors(&request.messages);
    assert!(
        errors.is_empty(),
        "request body ordering errors: {errors:?}"
    );
    assert_request_has_no_repair_placeholder(&request);
}

#[test]
fn build_chat_request_body_keeps_result_before_silent_lrc_subtask() {
    // The silent LRC subtask's Subagent call is appended to the root after the
    // run_command call and before its snapshot result reaches the root. The subtask's
    // later messages must not end up between that call and its result.
    let mut subtask = task_with_messages(vec![
        make_user_query_message("subtask-1", "req-2", "is it up?".to_owned(), &[]),
        make_tool_call_message("subtask-1", "req-2", "call-2", shell_tool()),
        make_tool_call_result_message(
            "subtask-1",
            "req-2",
            "call-2".to_owned(),
            r#"{"status":"done"}"#.to_owned(),
        ),
    ]);
    subtask.id = "subtask-1".to_owned();
    subtask.dependencies = Some(api::task::Dependencies {
        parent_task_id: "task-1".to_owned(),
    });
    let root = task_with_messages(vec![
        make_user_query_message("task-1", "req-1", "start the server".to_owned(), &[]),
        make_tool_call_message("task-1", "req-1", "call-1", shell_tool()),
        make_tool_call_message("task-1", "", "subagent-call-1", subagent_tool()),
        make_tool_call_result_message(
            "task-1",
            "req-1",
            "call-1".to_owned(),
            r#"{"status":"snapshot"}"#.to_owned(),
        ),
    ]);
    let params = RequestParams::new_for_test(vec![], vec![root, subtask]);

    let request = build_openai_request(&params)
        .expect("the silent subtask must not split a call from its result");
    let errors = strict_chat_completions_ordering_errors(&request.messages);
    assert!(
        errors.is_empty(),
        "request body ordering errors: {errors:?}"
    );
    let tool_response_ids: Vec<String> = request
        .messages
        .iter()
        .flat_map(|message| message.content.tool_responses())
        .map(|response| response.call_id.clone())
        .collect();
    assert_eq!(tool_response_ids, vec!["call-1", "call-2"]);
}

#[test]
fn build_chat_request_body_ignores_filtered_subagent_tool_call_result() {
    let params = request_params(
        vec![
            make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]),
            make_tool_call_message("task-1", "req-1", "subagent-call-1", subagent_tool()),
            make_tool_call_result_message(
                "task-1",
                "req-1",
                "subagent-call-1".to_owned(),
                r#"{"status":"spawned"}"#.to_owned(),
            ),
        ],
        vec![],
    );

    let request = build_openai_request(&params).expect("filtered subagent result should not block");
    let errors = strict_chat_completions_ordering_errors(&request.messages);
    assert!(
        errors.is_empty(),
        "request body ordering errors: {errors:?}"
    );
    assert!(
        request
            .messages
            .iter()
            .flat_map(|message| message.content.tool_responses())
            .all(|response| response.call_id != "subagent-call-1"),
        "filtered subagent ToolCallResult must not be sent outbound"
    );
}

#[test]
fn build_chat_request_body_emits_structured_repair_placeholder_only_for_accepted_repair() {
    let tool_call_message = make_tool_call_message("task-1", "req-1", "call-1", shell_tool());
    let assistant_message_id = tool_call_message.id.clone();
    let repair = RepairRecord::new(
        RepairSource::ForkedHistory,
        ToolCallKey::new("task-1", assistant_message_id, "call-1"),
    );
    let params = request_params_with_repair(
        vec![
            make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]),
            tool_call_message,
        ],
        vec![],
        RepairState::new(vec![repair]),
    );

    let request = build_openai_request(&params).expect("accepted repair should serialize");
    let response = request
        .messages
        .iter()
        .flat_map(|message| message.content.tool_responses())
        .find(|response| response.call_id == "call-1")
        .expect("repair placeholder response should be present");
    let payload: serde_json::Value =
        serde_json::from_str(&response.content).expect("placeholder should be JSON");
    let object = payload
        .as_object()
        .expect("placeholder should be an object");

    assert_eq!(
        object.keys().cloned().collect::<HashSet<_>>(),
        HashSet::from([
            "status".to_string(),
            "reason".to_string(),
            "note".to_string()
        ])
    );
    assert_eq!(payload["status"], "unavailable");
    assert_eq!(payload["reason"], "forked_history_repair");
    assert_eq!(
        payload["note"],
        "tool result was unavailable in repaired conversation history"
    );
    assert!(!response.content.contains("(tool 执行结果未保留)"));
    assert!(
        params.tasks[0].messages.iter().all(|message| !matches!(
            message.message,
            Some(api::message::Message::ToolCallResult(_))
        )),
        "accepted repair placeholders must remain outbound-only"
    );
}

#[test]
fn accepted_repair_log_summary_includes_source_counts_and_redacted_keys() {
    let repairs = vec![
        AcceptedRepair {
            record: RepairRecord::new(
                RepairSource::ForkedHistory,
                ToolCallKey::new("task-1", "assistant-1", "call-1"),
            ),
            tool_call: ToolCallRef::new(
                ToolCallKey::new("task-1", "assistant-1", "call-1"),
                kind(),
            ),
        },
        AcceptedRepair {
            record: RepairRecord::new(
                RepairSource::RestoredLegacyHistory,
                ToolCallKey::new("task-1", "assistant-2", "call-2"),
            ),
            tool_call: ToolCallRef::new(
                ToolCallKey::new("task-1", "assistant-2", "call-2"),
                RedactedToolKind::new("local_interception:webfetch"),
            ),
        },
    ];
    let context = ReadinessDiagnosticContext::new(
        "conversation-1",
        "attempt-1",
        ReadinessTriggerLayer::SerializerValidation,
    );

    let message = accepted_history_repair_log_message(&repairs, &context);

    assert!(message.contains("serializer accepted history repair"));
    assert!(message.contains("records=2"));
    assert!(message.contains("category=AcceptedHistoryRepair"));
    assert!(message.contains("forked_history=1"));
    assert!(message.contains("restored_legacy_history=1"));
    assert!(message.contains("conversation_id=conversation-1"));
    assert!(message.contains("trigger_layer=serializer_validation"));
    assert!(message.contains("request_attempt_id=attempt-1"));
    assert!(message.contains("task_id=task-1"));
    assert!(message.contains("assistant_tool_call_message_id=assistant-1"));
    assert!(message.contains("tool_call_id=call-1"));
    assert!(message.contains("redacted_tool_kind=local_interception:webfetch"));
    assert!(!message.contains(REPAIR_PLACEHOLDER_NOTE));
    assert!(!message.contains("secret user prompt"));
    assert!(!message.contains("raw tool arguments"));
    assert!(!message.contains("raw tool output"));
    assert!(!message.contains("raw local interception payload"));
}

#[test]
fn build_chat_request_body_honors_compaction_filtering_boundaries() {
    let hidden_user = make_user_query_message("task-1", "req-1", "hidden".to_owned(), &[]);
    let hidden_call = make_tool_call_message("task-1", "req-1", "hidden-call", shell_tool());
    let summary_user = make_user_query_message("task-1", "req-2", "/compact".to_owned(), &[]);
    let summary_assistant =
        make_agent_output_message("task-1", "req-2", "redacted summary".to_owned());
    let visible_user = make_user_query_message("task-1", "req-3", "visible".to_owned(), &[]);

    let mut compaction_state = CompactionState::default();
    compaction_state.push_completed(CompletedCompaction {
        user_msg_id: summary_user.id.clone(),
        assistant_msg_id: summary_assistant.id.clone(),
        head_message_ids: vec![hidden_user.id.clone(), hidden_call.id.clone()],
        tail_start_id: Some(visible_user.id.clone()),
        summary_text: Some("redacted summary".to_owned()),
        auto: false,
        overflow: false,
    });

    let mut params = request_params(
        vec![
            hidden_user.clone(),
            hidden_call.clone(),
            summary_user.clone(),
            summary_assistant.clone(),
            visible_user.clone(),
        ],
        vec![],
    );
    params.compaction_state = Some(compaction_state.clone());

    let request =
        build_openai_request(&params).expect("hidden historical tool-call gap should not block");
    let errors = strict_chat_completions_ordering_errors(&request.messages);
    assert!(
        errors.is_empty(),
        "request body ordering errors: {errors:?}"
    );
    assert_request_has_no_repair_placeholder(&request);

    let visible_call = make_tool_call_message("task-1", "req-3", "visible-call", shell_tool());
    let mut params = request_params(
        vec![
            hidden_user,
            hidden_call,
            summary_user,
            summary_assistant,
            visible_user,
            visible_call,
        ],
        vec![],
    );
    params.compaction_state = Some(compaction_state);

    assert_build_request_blocked(params, "MissingResultWithoutRepairSource");
}

#[test]
fn smoke_build_chat_request_simple_user_query_succeeds() {
    let params = request_params(
        vec![make_user_query_message(
            "task-1",
            "req-1",
            "hello".to_owned(),
            &[],
        )],
        vec![user_query_input("hello")],
    );
    let request = build_openai_request(&params).expect("simple user query should serialize");
    assert!(
        !request.messages.is_empty(),
        "expected at least one chat message"
    );
    assert_request_has_no_repair_placeholder(&request);
}

#[test]
fn smoke_build_chat_request_pending_live_tool_call_is_pending_not_blocked() {
    let user_message = make_user_query_message("task-1", "req-1", "hi".to_owned(), &[]);
    let tool_call_message = make_tool_call_message("task-1", "req-1", "call-1", shell_tool());
    let assistant_message_id = tool_call_message.id.clone();
    let params = request_params(
        vec![user_message, tool_call_message],
        vec![user_query_input("continue")],
    );

    let pending_report = classify_byop_controller_readiness_with_live_tool_calls(
        &params,
        vec![LiveToolCall::new(
            ToolCallRef::new(
                ToolCallKey::new("task-1", assistant_message_id, "call-1"),
                kind(),
            ),
            LiveToolCallState::Running,
        )],
    );
    assert!(
        matches!(
            pending_report.state,
            ReadinessState::PendingToolResults { .. }
        ),
        "running tool should wait, not block: {:?}",
        pending_report.state
    );

    let build_result = build_openai_request(&params);
    assert!(
        build_result.is_err(),
        "serializer must not send while tool is still running"
    );
}
