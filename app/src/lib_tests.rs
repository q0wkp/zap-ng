// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; removed the app's API key, read only on Warp's removed dogfood channels.

use super::*;

/// 构造一个 CLI `agent run` 的启动模式,用于验证 headless / GUI 判定。
fn command_line_launch_mode(gui: bool) -> LaunchMode {
    let args = warp_cli::agent::RunAgentArgs {
        prompt_arg: warp_cli::agent::PromptArg {
            prompt: Some("hello".to_owned()),
            saved_prompt: None,
        },
        model: Default::default(),
        config_file: Default::default(),
        skill: None,
        name: None,
        cwd: None,
        gui,
        share: warp_cli::share::ShareArgs { share: None },
        mcp_specs: Vec::new(),
        mcp_servers: Vec::new(),
        strict_mcp_startup: false,
        mcp_startup_timeout: None,
        idle_on_complete: None,
        sandboxed: false,
        bedrock_inference_role: None,
        computer_use: Default::default(),
        profile: None,
        harness: Default::default(),
        harness_transport: None,
    };

    LaunchMode::CommandLine {
        command: CliCommand::Agent(AgentCommand::Run(Box::new(args))),
        global_options: GlobalOptions::default(),
        debug: false,
        is_sandboxed: false,
        computer_use_override: None,
    }
}

#[test]
fn headless_modes_do_not_start_local_http_server() {
    // 同机共存的 headless 进程(daemon、proxy、CLI)不能再抢占固定端口的本地 HTTP server。
    assert!(
        !LaunchMode::RemoteServerDaemon {
            identity_key: "test".to_string(),
        }
        .should_start_local_http_server()
    );
    assert!(!LaunchMode::RemoteServerProxy.should_start_local_http_server());
    assert!(!command_line_launch_mode(/* gui */ false).should_start_local_http_server());
}

#[test]
fn gui_modes_start_local_http_server() {
    assert!(
        LaunchMode::App {
            args: Default::default(),
        }
        .should_start_local_http_server()
    );
    assert!(LaunchMode::new_for_unit_test().should_start_local_http_server());
    // `agent run --gui` 会拉起 GUI 窗口,因此仍然需要本地 HTTP server。
    assert!(command_line_launch_mode(/* gui */ true).should_start_local_http_server());
}

fn parsed_command_line_launch_mode(arguments: &[&str]) -> LaunchMode {
    use clap::Parser as _;

    let args =
        warp_cli::Args::try_parse_from(std::iter::once("oz").chain(arguments.iter().copied()))
            .expect("arguments should parse");
    let Some(warp_cli::Command::CommandLine(command)) = args.command() else {
        panic!("expected a CLI command: {arguments:?}");
    };
    LaunchMode::command_line(
        command.as_ref().clone(),
        args.global_options().clone(),
        args.debug(),
    )
}

fn computer_use_override(launch_mode: &LaunchMode) -> Option<bool> {
    let LaunchMode::CommandLine {
        computer_use_override,
        ..
    } = launch_mode
    else {
        panic!("expected a CLI launch mode");
    };
    *computer_use_override
}

#[test]
fn agent_run_without_flags_is_unsandboxed_and_leaves_computer_use_to_defaults() {
    let launch_mode = parsed_command_line_launch_mode(&["agent", "run", "--prompt", "test"]);

    assert!(!launch_mode.is_sandboxed());
    assert_eq!(computer_use_override(&launch_mode), None);
}

#[test]
fn agent_run_preserves_sandboxed_and_enabled_computer_use() {
    let launch_mode = parsed_command_line_launch_mode(&[
        "agent",
        "run",
        "--prompt",
        "test",
        "--sandboxed",
        "--computer-use",
    ]);

    assert!(launch_mode.is_sandboxed());
    assert_eq!(computer_use_override(&launch_mode), Some(true));
}

#[test]
fn agent_run_preserves_disabled_computer_use() {
    let launch_mode =
        parsed_command_line_launch_mode(&["agent", "run", "--prompt", "test", "--no-computer-use"]);

    assert!(!launch_mode.is_sandboxed());
    assert_eq!(computer_use_override(&launch_mode), Some(false));
}

#[test]
fn non_agent_command_is_unsandboxed_and_leaves_computer_use_to_defaults() {
    let launch_mode = parsed_command_line_launch_mode(&["whoami"]);

    assert!(!launch_mode.is_sandboxed());
    assert_eq!(computer_use_override(&launch_mode), None);
}

#[test]
fn command_line_launch_runs_in_sdk_execution_mode() {
    let launch_mode = parsed_command_line_launch_mode(&["whoami"]);

    assert_eq!(launch_mode.execution_mode(), ExecutionMode::Sdk);
}
