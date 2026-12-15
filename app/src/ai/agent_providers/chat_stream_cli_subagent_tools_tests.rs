// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::ai::agent::{MCPContext, MCPServer};

fn params_with_mcp_tool() -> RequestParams {
    let schema = json!({ "type": "object", "properties": {} })
        .as_object()
        .unwrap()
        .clone();
    let mut params = RequestParams::new_for_test(vec![], vec![]);
    params.web_search_enabled = true;
    params.mcp_context = Some(MCPContext {
        #[allow(deprecated)]
        resources: vec![],
        #[allow(deprecated)]
        tools: vec![],
        servers: vec![MCPServer {
            id: "id-a".to_owned(),
            name: "server-a".to_owned(),
            description: String::new(),
            resources: vec![],
            tools: vec![rmcp::model::Tool::new(
                "lookup",
                "Looks things up",
                Arc::new(schema),
            )],
        }],
    });
    params
}

fn offered_tools(params: &RequestParams) -> Vec<String> {
    let names = available_tool_names(params);
    let array: Vec<String> = build_tools_array(params)
        .into_iter()
        .map(|tool| AsRef::<str>::as_ref(&tool.name).to_owned())
        .collect();
    assert_eq!(
        names, array,
        "the prompt and the request must list the same tools"
    );
    names
}

#[test]
fn cli_subagent_turn_is_offered_only_the_cli_agent_tools() {
    let mut params = params_with_mcp_tool();
    params.lrc_command_id = Some("block-1".to_owned());
    params.lrc_should_spawn_subagent = true;

    let mut offered = offered_tools(&params);
    offered.sort();
    let mut expected: Vec<String> = CLI_SUBAGENT_TOOLS
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    expected.sort();
    assert_eq!(offered, expected);
}

#[test]
fn every_cli_agent_tool_is_a_registered_tool() {
    for name in CLI_SUBAGENT_TOOLS {
        assert!(
            tools::lookup(name).is_some(),
            "{name} is not in the registry"
        );
    }
}

/// A remote session without the SSH extension has no way to run the file tools, so they are
/// withheld and the model is told how to work with files instead.
#[test]
fn remote_session_without_extension_withholds_file_tools() {
    use crate::ai::blocklist::SessionContext;
    use crate::terminal::model::session::SessionType;

    let mut params = RequestParams::new_for_test(vec![], vec![]);
    params.session_context =
        SessionContext::new_for_test_with_session_type(SessionType::WarpifiedRemote {
            host_id: None,
        });
    let offered = available_tool_names(&params);
    for name in REMOTE_SERVER_FILE_TOOLS {
        assert!(
            !offered.iter().any(|offered| offered == name),
            "{name} offered"
        );
    }
    let block = render_remote_file_tools_unavailable_block(&params).unwrap();
    assert!(block.contains("run_shell_command"), "{block}");

    params.lrc_command_id = Some("block-1".to_owned());
    let block = render_remote_file_tools_unavailable_block(&params).unwrap();
    assert!(!block.contains("run_shell_command"), "{block}");

    for session_type in [
        SessionType::WarpifiedRemote {
            host_id: Some(warp_util::host_id::HostId::new("host-1".to_owned())),
        },
        SessionType::Local,
    ] {
        let mut params = RequestParams::new_for_test(vec![], vec![]);
        params.session_context = SessionContext::new_for_test_with_session_type(session_type);
        let offered = available_tool_names(&params);
        for name in REMOTE_SERVER_FILE_TOOLS {
            assert!(
                offered.iter().any(|offered| offered == name),
                "{name} withheld"
            );
        }
        assert!(render_remote_file_tools_unavailable_block(&params).is_none());
    }
}

/// Only offered tools may run: webfetch is rejected while web access is off, and a tag-in
/// turn rejects the tools it did not offer.
#[test]
fn unoffered_tool_calls_are_rejected() {
    let mut params = RequestParams::new_for_test(vec![], vec![]);
    params.web_search_enabled = false;
    let offered = available_tool_names(&params);
    assert!(!is_offered_tool(&offered, tools::webfetch::TOOL_NAME));
    assert!(is_offered_tool(&offered, "apply_file_diffs"));

    params.lrc_command_id = Some("block-1".to_owned());
    params.lrc_should_spawn_subagent = true;
    let offered = available_tool_names(&params);
    for name in ["apply_file_diffs", "run_shell_command"] {
        assert!(
            !is_offered_tool(&offered, name),
            "{name} accepted on a tag-in turn"
        );
    }
    assert!(is_offered_tool(
        &offered,
        "write_to_long_running_shell_command"
    ));

    let error = tool_not_available_error("apply_file_diffs");
    assert!(error.contains(r#""error":"tool_not_available""#), "{error}");
    assert!(error.contains(r#""tool":"apply_file_diffs""#), "{error}");
}

#[test]
fn turn_attached_to_a_running_command_keeps_its_tools() {
    let mut params = params_with_mcp_tool();
    params.lrc_command_id = Some("block-1".to_owned());

    let offered = offered_tools(&params);
    assert!(!offered.iter().any(|name| name == "run_shell_command"));
    for name in [
        "apply_file_diffs",
        "ask_user_question",
        tools::webfetch::TOOL_NAME,
    ] {
        assert!(offered.iter().any(|tool| tool == name), "{name}");
    }
    assert!(
        offered.iter().any(|name| tools::mcp::is_mcp_function(name)),
        "{offered:?}"
    );
}
