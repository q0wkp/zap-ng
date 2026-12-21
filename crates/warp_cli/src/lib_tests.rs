// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

// ZapNG Wave 7-2:`environment` CLI 随 cloud ambient agent 主体物理删。
use std::ffi::OsString;

use clap::Parser;

use super::*;
use crate::agent::{AgentCommand, Harness, HarnessTransport};

#[test]
fn agent_run_parses_harness_transport() {
    let parse = |extra: &[&str]| {
        let args = Args::try_parse_from(
            [
                "warp",
                "agent",
                "run",
                "--prompt",
                "hi",
                "--harness",
                "claude",
            ]
            .into_iter()
            .chain(extra.iter().copied()),
        )
        .unwrap();
        let Some(Command::CommandLine(boxed_cmd)) = args.command else {
            panic!("Expected `warp agent run` command");
        };
        let CliCommand::Agent(AgentCommand::Run(run_args)) = *boxed_cmd else {
            panic!("Expected `warp agent run` command");
        };
        run_args
    };

    let default = parse(&[]);
    assert_eq!(default.harness_transport, None);

    let acp = parse(&["--harness-transport", "acp"]);
    assert_eq!(acp.harness_transport, Some(HarnessTransport::Acp));

    let pty = parse(&["--harness-transport", "pty"]);
    assert_eq!(pty.harness_transport, Some(HarnessTransport::Pty));

    Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hi",
        "--harness-transport",
        "telepathy",
    ])
    .expect_err("unknown transports must fail parsing");
}

#[test]
fn agent_run_parses_the_zapng_harness_name() {
    let args = Args::try_parse_from([
        "zapng",
        "agent",
        "run",
        "--prompt",
        "hi",
        "--harness",
        "zapng",
    ])
    .unwrap();
    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = *boxed_cmd else {
        panic!("Expected `agent run` command");
    };
    assert_eq!(run_args.harness, Harness::Oz);
}

#[test]
fn agent_run_rejects_the_old_oz_harness_name() {
    Args::try_parse_from(["zapng", "agent", "run", "--prompt", "hi", "--harness", "oz"])
        .expect_err("the old harness name must not parse");
}

#[test]
fn oz_and_warp_env_var_constants_name_the_same_variables() {
    for (oz_name, warp_name) in [
        (OZ_RUN_ID_ENV, WARP_RUN_ID_ENV),
        (OZ_PARENT_RUN_ID_ENV, WARP_PARENT_RUN_ID_ENV),
        (OZ_CLI_ENV, WARP_CLI_ENV),
        (OZ_HARNESS_ENV, WARP_HARNESS_ENV),
    ] {
        let suffix = oz_name
            .strip_prefix("OZ_")
            .unwrap_or_else(|| panic!("{oz_name} should be OZ_-prefixed"));
        assert_eq!(
            warp_name,
            format!("WARP_{suffix}"),
            "{warp_name} does not correspond to {oz_name}"
        );
    }
}

#[test]
#[serial_test::serial]
fn help_hides_api_key_env_value() {
    const API_KEY: &str = "warp-cli-test-api-key-NOT-REAL";

    let previous_api_key = set_env_var("WARP_API_KEY", API_KEY);

    let mut command = <Args as clap::CommandFactory>::command();
    let top_level_help = command.render_long_help().to_string();
    let args = Args::try_parse_from(["warp", "whoami"]).expect("API key env var should parse");

    restore_env_var("WARP_API_KEY", previous_api_key);

    assert!(
        top_level_help.contains("WARP_API_KEY"),
        "help should identify the API key environment variable:\n{top_level_help}"
    );
    assert!(
        !top_level_help.contains(API_KEY),
        "help should not reveal the API key environment value:\n{top_level_help}"
    );
    assert_eq!(args.api_key().map(String::as_str), Some(API_KEY));
}

fn set_env_var(name: &str, value: &str) -> Option<OsString> {
    let previous = std::env::var_os(name);
    // Safety: tests that mutate process environment are marked `serial` so
    // we do not race with other environment readers/writers in this crate.
    unsafe { std::env::set_var(name, value) };
    previous
}

fn restore_env_var(name: &str, previous: Option<OsString>) {
    match previous {
        // Safety: tests that mutate process environment are marked `serial` so
        // we do not race with other environment readers/writers in this crate.
        Some(value) => unsafe { std::env::set_var(name, value) },
        // Safety: tests that mutate process environment are marked `serial` so
        // we do not race with other environment readers/writers in this crate.
        None => unsafe { std::env::remove_var(name) },
    }
}

#[test]
fn agent_run_accepts_model() {
    let args = Args::try_parse_from([
        "warp", "agent", "run", "--prompt", "hello", "--model", "gpt-4o",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert_eq!(run_args.model.model.as_deref(), Some("gpt-4o"));
}

#[test]
fn agent_run_accepts_hidden_bedrock_inference_role_flag() {
    let args = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hello",
        "--bedrock-inference-role",
        "arn:aws:iam::123456789012:role/test",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert_eq!(
        run_args.bedrock_inference_role.as_deref(),
        Some("arn:aws:iam::123456789012:role/test")
    );
}

#[test]
fn model_list_parses() {
    let args = Args::try_parse_from(["warp", "model", "list"]).unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp model list` command");
    };
    let CliCommand::Model(model_cmd) = boxed_cmd.as_ref() else {
        panic!("Expected `warp model` command");
    };

    assert!(matches!(model_cmd, crate::model::ModelCommand::List));
}

#[test]
fn api_key_before_subcommand_parses() {
    // Regression test: `warp --api-key KEY <subcommand>` should work.
    let args = Args::try_parse_from(["warp", "--api-key", "test-key", "model", "list"]).unwrap();

    assert_eq!(args.api_key(), Some(&"test-key".to_string()));
    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp model list` command");
    };
    assert!(matches!(
        boxed_cmd.as_ref(),
        CliCommand::Model(crate::model::ModelCommand::List)
    ));
}

#[test]
fn debug_before_subcommand_parses() {
    // Regression test: `warp --debug <subcommand>` should work.
    let args = Args::try_parse_from(["warp", "--debug", "model", "list"]).unwrap();

    assert!(args.debug());
    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp model list` command");
    };
    assert!(matches!(
        boxed_cmd.as_ref(),
        CliCommand::Model(crate::model::ModelCommand::List)
    ));
}

#[test]
fn multiple_global_flags_before_subcommand_parse() {
    // Both --api-key and --debug before the subcommand should work.
    let args = Args::try_parse_from(["warp", "--api-key", "test-key", "--debug", "model", "list"])
        .unwrap();

    assert_eq!(args.api_key(), Some(&"test-key".to_string()));
    assert!(args.debug());
    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp model list` command");
    };
    assert!(matches!(
        boxed_cmd.as_ref(),
        CliCommand::Model(crate::model::ModelCommand::List)
    ));
}

#[test]
fn agent_run_accepts_file() {
    let args = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hello",
        "--file",
        "config.yaml",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert_eq!(
        run_args.config_file.file.as_ref().and_then(|p| p.to_str()),
        Some("config.yaml")
    );
}

#[test]
fn agent_run_accepts_idle_on_complete_flag() {
    let args = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hello",
        "--idle-on-complete",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert_eq!(
        run_args.idle_on_complete,
        Some(humantime::Duration::from(std::time::Duration::from_secs(
            45 * 60
        )))
    );
}

#[test]
fn agent_run_accepts_idle_on_complete_duration() {
    let args = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hello",
        "--idle-on-complete",
        "10m",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert_eq!(
        run_args.idle_on_complete,
        Some(humantime::Duration::from(std::time::Duration::from_secs(
            10 * 60
        )))
    );
}

#[test]
fn agent_run_rejects_without_prompt_or_skill() {
    let result = Args::try_parse_from(["warp", "agent", "run", "--model", "gpt-4o"]);
    assert!(result.is_err());
    let err = result.unwrap_err();
    let err_str = err.to_string();
    assert!(err_str.contains("prompt_group") || err_str.contains("required"));
}

#[test]
fn agent_run_accepts_prompt_only() {
    let args = Args::try_parse_from(["warp", "agent", "run", "--prompt", "hello"]).unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert_eq!(run_args.prompt_arg.prompt.as_deref(), Some("hello"));
    assert!(run_args.prompt_arg.saved_prompt.is_none());
    assert!(run_args.skill.is_none());
}

#[test]
fn agent_run_accepts_saved_prompt_only() {
    let args = Args::try_parse_from(["warp", "agent", "run", "--saved-prompt", "sp-123"]).unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert!(run_args.prompt_arg.prompt.is_none());
    assert_eq!(run_args.prompt_arg.saved_prompt.as_deref(), Some("sp-123"));
    assert!(run_args.skill.is_none());
}

#[test]
fn agent_run_accepts_skill_only() {
    let args = Args::try_parse_from(["warp", "agent", "run", "--skill", "my-skill"]).unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert!(run_args.prompt_arg.prompt.is_none());
    assert!(run_args.skill.is_some());
}

#[test]
fn agent_run_accepts_prompt_and_skill() {
    let args = Args::try_parse_from([
        "warp", "agent", "run", "--prompt", "do stuff", "--skill", "my-skill",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert_eq!(run_args.prompt_arg.prompt.as_deref(), Some("do stuff"));
    assert!(run_args.skill.is_some());
}

#[test]
fn agent_run_accepts_saved_prompt_and_skill() {
    let args = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--saved-prompt",
        "sp-1",
        "--skill",
        "my-skill",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert_eq!(run_args.prompt_arg.saved_prompt.as_deref(), Some("sp-1"));
    assert!(run_args.skill.is_some());
}

#[test]
fn agent_run_rejects_prompt_and_saved_prompt() {
    let result = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hello",
        "--saved-prompt",
        "sp-1",
    ]);
    assert!(result.is_err());
}

#[test]
fn run_command_is_removed() {
    let result = Args::try_parse_from(["warp", "run", "message"]);
    assert!(result.is_err());
}

// ZapNG Wave 7-2:environment_image_list_parses / environment_create_accepts_description /
// environment_create_description_max_length / environment_update_accepts_description /
// environment_update_accepts_remove_description 随 cloud ambient agent 主体子系统物理删。

#[test]
fn agent_run_accepts_computer_use_flag() {
    let args = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hello",
        "--computer-use",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert!(run_args.computer_use.computer_use);
    assert!(!run_args.computer_use.no_computer_use);
    assert_eq!(run_args.computer_use.computer_use_override(), Some(true));
}

#[test]
fn agent_run_accepts_no_computer_use_flag() {
    let args = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hello",
        "--no-computer-use",
    ])
    .unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert!(!run_args.computer_use.computer_use);
    assert!(run_args.computer_use.no_computer_use);
    assert_eq!(run_args.computer_use.computer_use_override(), Some(false));
}

#[test]
fn agent_run_rejects_both_computer_use_flags() {
    let result = Args::try_parse_from([
        "warp",
        "agent",
        "run",
        "--prompt",
        "hello",
        "--computer-use",
        "--no-computer-use",
    ]);

    assert!(result.is_err());
}

#[test]
fn agent_run_defaults_to_no_computer_use_override() {
    let args = Args::try_parse_from(["warp", "agent", "run", "--prompt", "hello"]).unwrap();

    let Some(Command::CommandLine(boxed_cmd)) = args.command else {
        panic!("Expected `warp agent run` command");
    };
    let CliCommand::Agent(AgentCommand::Run(run_args)) = boxed_cmd.as_ref() else {
        panic!("Expected `warp agent run` command");
    };

    assert!(!run_args.computer_use.computer_use);
    assert!(!run_args.computer_use.no_computer_use);
    assert_eq!(run_args.computer_use.computer_use_override(), None);
}
#[test]
fn harness_parse_orchestration_harness_accepts_aliases() {
    assert_eq!(
        Harness::parse_orchestration_harness("pi"),
        Some(Harness::Pi)
    );
    assert_eq!(
        Harness::parse_orchestration_harness("antigravity"),
        Some(Harness::Antigravity)
    );
    assert_eq!(Harness::parse_local_child_harness("antigravity"), None);
    assert_eq!(
        Harness::parse_orchestration_harness("claude-code"),
        Some(Harness::Claude)
    );
    assert_eq!(
        Harness::parse_orchestration_harness("open_code"),
        Some(Harness::OpenCode)
    );
}

#[test]
fn harness_parse_local_child_harness_rejects_oz() {
    assert_eq!(Harness::parse_local_child_harness("oz"), None);
    assert_eq!(Harness::parse_local_child_harness("pi"), None);
    assert_eq!(
        Harness::parse_local_child_harness("opencode"),
        Some(Harness::OpenCode)
    );
}

#[test]
fn harness_parse_orchestration_harness_accepts_zapng() {
    assert_eq!(
        Harness::parse_orchestration_harness("zapng"),
        Some(Harness::Oz)
    );
    assert_eq!(Harness::parse_orchestration_harness("oz"), None);
}

#[test]
fn harness_parse_orchestration_harness_accepts_codex() {
    assert_eq!(
        Harness::parse_orchestration_harness("codex"),
        Some(Harness::Codex)
    );
}

#[test]
fn harness_parse_local_child_harness_rejects_codex() {
    assert_eq!(Harness::parse_local_child_harness("codex"), None);
}
