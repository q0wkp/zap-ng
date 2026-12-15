// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warp_multi_agent_api as wire;

use super::*;

const BASE_MODEL: &str = "byop:base";
const CLI_AGENT_MODEL: &str = "byop:full-terminal-use";

#[allow(deprecated)]
fn conversation_with_cli_subagent(cli_task_id: &str) -> AIConversation {
    let subagent_call = wire::Message {
        fetched_memories: vec![],
        id: "subagent-call".to_string(),
        task_id: "root-task".to_string(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(wire::message::Message::ToolCall(wire::message::ToolCall {
            tool_call_id: "subagent-call".to_string(),
            tool: Some(wire::message::tool_call::Tool::Subagent(
                wire::message::tool_call::Subagent {
                    task_id: cli_task_id.to_string(),
                    payload: String::new(),
                    metadata: Some(wire::message::tool_call::subagent::Metadata::Cli(
                        wire::message::tool_call::subagent::CliSubagent {
                            command_id: "block-1".to_string(),
                        },
                    )),
                },
            )),
        })),
        request_id: "request-1".to_string(),
        timestamp: None,
    };
    AIConversation::new_restored(
        AIConversationId::new(),
        vec![
            wire::Task {
                id: "root-task".to_string(),
                messages: vec![subagent_call],
                dependencies: None,
                description: String::new(),
                summary: String::new(),
                server_data: String::new(),
            },
            wire::Task {
                id: cli_task_id.to_string(),
                messages: vec![],
                dependencies: Some(wire::task::Dependencies {
                    parent_task_id: "root-task".to_string(),
                }),
                description: String::new(),
                summary: String::new(),
                server_data: String::new(),
            },
        ],
        None,
    )
    .unwrap()
}

fn request_for_tasks(conversation: &AIConversation, task_ids: &[&str]) -> RequestInput {
    RequestInput {
        conversation_id: conversation.id(),
        input_messages: task_ids
            .iter()
            .map(|id| (TaskId::new(id.to_string()), Vec::new()))
            .collect(),
        working_directory: None,
        model_id: LLMId::from(BASE_MODEL),
        coding_model_id: LLMId::from(BASE_MODEL),
        cli_agent_model_id: LLMId::from(CLI_AGENT_MODEL),
        computer_use_model_id: LLMId::from(BASE_MODEL),
        shared_session_response_initiator: None,
        request_start_ts: Local::now(),
        supported_tools_override: None,
    }
}

#[test]
fn a_cli_subagent_turn_uses_the_full_terminal_use_model() {
    let conversation = conversation_with_cli_subagent("cli-task");
    assert!(
        conversation
            .get_task(&TaskId::new("cli-task".to_string()))
            .is_some_and(|task| task.is_cli_subagent())
    );

    let mut request = request_for_tasks(&conversation, &["cli-task", "cli-task"]);
    request.route_cli_subagent_turn_to_cli_agent_model(&conversation);
    assert_eq!(request.model_id, LLMId::from(CLI_AGENT_MODEL));
}

#[test]
fn other_turns_keep_the_base_model() {
    let conversation = conversation_with_cli_subagent("cli-task");

    let mut root_turn = request_for_tasks(&conversation, &["root-task"]);
    root_turn.route_cli_subagent_turn_to_cli_agent_model(&conversation);
    assert_eq!(root_turn.model_id, LLMId::from(BASE_MODEL));

    let mut several_tasks = request_for_tasks(&conversation, &["cli-task", "root-task"]);
    several_tasks.route_cli_subagent_turn_to_cli_agent_model(&conversation);
    assert_eq!(several_tasks.model_id, LLMId::from(BASE_MODEL));
}
