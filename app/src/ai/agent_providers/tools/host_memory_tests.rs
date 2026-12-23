// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use serial_test::serial;
use zap_ng_ssh_manager::profiles::MEMORY_CONTEXT_LIMIT;

use super::*;
use crate::ai::agent_providers::secret_redaction::tests::{SECRET, SecretPattern};

fn host(directory: &std::path::Path, owner: MemoryOwner) -> HostMemory {
    HostMemory {
        owner,
        name: "web-1".into(),
        path: directory.join("memory.md"),
        text: String::new(),
    }
}

fn profile_host(directory: &tempfile::TempDir) -> HostMemory {
    host(directory.path(), MemoryOwner::Profile("p".into()))
}

fn note(text: &str) -> String {
    json!({ "note": text }).to_string()
}

#[test]
fn the_description_says_when_the_tool_may_be_called() {
    let description = REMEMBER_FOR_SSH_HOST.description;
    for rule in [
        "ONLY when the user explicitly asks you to remember",
        "\"记住 …\"",
        "Never call it on your own initiative",
        "not at the end of a task",
        "Never write passwords, tokens, API keys, private keys or other secrets, even when asked",
        "tell the user so instead of retrying",
    ] {
        assert!(description.contains(rule), "missing: {rule}");
    }
    // The system prompt carries the same rule in one line.
    let prompt = include_str!("../prompts/agent_prompt.toml");
    assert!(prompt.contains(
        "`remember_for_ssh_host`: call it only when the user asks you to remember or note \
         something for the SSH host the terminal is on, never on your own initiative, and \
         never with a password, token or key."
    ));
}

#[test]
fn the_tool_is_defined_whether_or_not_the_terminal_is_in_an_ssh_session() {
    assert!(
        crate::ai::agent_providers::tools::REGISTRY
            .iter()
            .any(|tool| tool.name == TOOL_NAME)
    );
    assert_eq!(
        (REMEMBER_FOR_SSH_HOST.parameters)()["required"],
        json!(["note"])
    );
}

#[test]
fn outside_an_ssh_session_the_call_is_refused_and_nothing_is_written() {
    let result = run(&note("the disk is small"), None);
    assert_eq!(result["error"], "no_ssh_host");
    assert_eq!(result["tool"], TOOL_NAME);
    // The mark by which the result goes on to the model.
    assert_eq!(result["_byop_intercepted"], true);
}

#[test]
fn a_note_is_appended_to_the_hosts_memory() {
    let directory = tempfile::tempdir().unwrap();
    let host = profile_host(&directory);
    std::fs::write(&host.path, "# web-1\n").unwrap();
    let result = run(&note("deploys go through make"), Some(&host));
    assert_eq!(result["status"], "ok");
    assert_eq!(result["_byop_intercepted"], true);
    assert_eq!(result["message"], "Added to the memory of web-1.");
    assert_eq!(
        std::fs::read_to_string(&host.path).unwrap(),
        "# web-1\n- deploys go through make\n"
    );
}

#[test]
fn arguments_that_are_not_a_note_are_refused() {
    let directory = tempfile::tempdir().unwrap();
    let host = profile_host(&directory);
    for args in ["", "{}", r#"{"note": 3}"#, r#"{"text": "x"}"#] {
        let result = run(args, Some(&host));
        assert_eq!(result["error"], "invalid_arguments", "{args}");
        assert_eq!(result["_byop_intercepted"], true);
    }
    assert_eq!(run(&note("  "), Some(&host))["error"], "invalid_arguments");
    assert!(!host.path.exists());
}

#[test]
#[serial]
fn a_secret_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    let host = profile_host(&directory);
    let result = run(
        &note("-----BEGIN OPENSSH PRIVATE KEY----- b3BlbnNzaC1rZXk"),
        Some(&host),
    );
    assert_eq!(result["error"], "secret_refused");

    // What the detector of outbound requests finds is refused too.
    let _pattern = SecretPattern::set();
    let result = run(&note(&format!("the deploy key is {SECRET}")), Some(&host));
    assert_eq!(result["error"], "secret_refused");
    assert!(!result.to_string().contains(SECRET));
    assert!(!host.path.exists());
}

#[test]
fn a_full_memory_takes_no_more() {
    let directory = tempfile::tempdir().unwrap();
    let host = profile_host(&directory);
    let full = format!("{}\n", "y".repeat(MEMORY_CONTEXT_LIMIT - 4));
    std::fs::write(&host.path, &full).unwrap();
    let result = run(&note("one more"), Some(&host));
    assert_eq!(result["error"], "memory_full");
    assert_eq!(std::fs::read_to_string(&host.path).unwrap(), full);
}

#[test]
fn only_a_host_of_the_ssh_configuration_gets_its_directory_with_the_note() {
    let directory = tempfile::tempdir().unwrap();
    // A profile whose directory went (renamed or deleted meanwhile) is not made again.
    let gone = host(
        &directory.path().join("gone"),
        MemoryOwner::Profile("p".into()),
    );
    assert_eq!(run(&note("x"), Some(&gone))["error"], "write_failed");
    assert!(!directory.path().join("gone").exists());

    let alias = host(
        &directory.path().join("openssh").join("bastion"),
        MemoryOwner::OpenSsh("bastion".into()),
    );
    assert_eq!(run(&note("jump host"), Some(&alias))["status"], "ok");
    assert_eq!(
        std::fs::read_to_string(&alias.path).unwrap(),
        "- jump host\n"
    );
}
