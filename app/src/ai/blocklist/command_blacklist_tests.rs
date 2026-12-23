// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn blacklist(patterns: &[&str]) -> Vec<AgentModeCommandExecutionPredicate> {
    patterns
        .iter()
        .map(|pattern| AgentModeCommandExecutionPredicate::new_regex(pattern).unwrap())
        .collect()
}

fn blocks(patterns: &[&str], command: &str) -> bool {
    matches(&blacklist(patterns), command, EscapeChar::Backslash)
}

#[test]
fn an_entry_matches_a_whole_command_only() {
    let list = ["rm -rf /"];
    assert!(blocks(&list, "rm -rf /"));
    assert!(blocks(&list, "  rm -rf /  "));
    assert!(!blocks(&list, "rm -rf /tmp/build"));
    assert!(!blocks(&list, "echo rm -rf /"));
    assert!(!blocks(&[], "rm -rf /"));
}

#[test]
fn every_command_of_a_command_line_is_checked() {
    let list = ["rm -rf /", "mkfs.*"];
    for command in [
        "cd /tmp && rm -rf /",
        "true || rm -rf /",
        "ls; rm -rf /",
        "ls\nrm -rf /",
        "ls | mkfs.ext4 /dev/sda1",
        "sleep 1 & rm -rf /",
        "echo $(rm -rf /)",
        "rm -rf \\\n/",
        "rm -rf\\\n /",
        "rm -r\\\nf /",
        "rm -rf \\\n  \\\n /",
    ] {
        assert!(blocks(&list, command), "{command:?}");
    }
    assert!(!blocks(&list, "cd /tmp && ls; echo done | cat"));
}

#[test]
fn leading_variable_assignments_do_not_hide_a_command() {
    assert!(blocks(&["rm -rf /"], "FORCE=1 LANG=C rm -rf /"));
    assert!(blocks(&["rm -rf /"], "ls && FORCE=1 rm -rf /"));
}

#[test]
fn a_powershell_line_continuation_is_joined() {
    assert!(matches(
        &blacklist(&["Remove-Item -Recurse /"]),
        "Remove-Item -Recurse `\n/",
        EscapeChar::Backtick
    ));
}

/// What the list does not see, so that nobody takes a change here for a regression: a command
/// inside a quoted string, and a command behind a wrapper the entry does not allow for.
#[test]
fn quoted_commands_and_wrappers_are_not_seen() {
    let list = ["rm -rf /"];
    assert!(!blocks(&list, "sh -c 'rm -rf /'"));
    assert!(!blocks(&list, "sudo rm -rf /"));
    assert!(blocks(&["(sudo +)?rm -rf /"], "sudo rm -rf /"));
}

#[test]
fn input_to_a_running_command_is_checked_line_by_line() {
    let list = blacklist(&["rm -rf /"]);
    let escape = EscapeChar::Backslash;
    assert!(input_matches(&list, b"rm -rf /\n", escape));
    assert!(input_matches(&list, b"ls\r\nrm -rf /\r", escape));
    assert!(input_matches(&list, b"ls && rm -rf /", escape));
    assert!(!input_matches(&list, b"y\n", escape));
    assert!(!input_matches(&list, b"\x03", escape));
    assert!(!input_matches(&[], b"rm -rf /\n", escape));
}

#[test]
fn only_the_blacklists_own_denial_is_a_blocked_input_result() {
    assert!(is_blocked_input_result(
        &AIAgentActionResultType::DeniedByHook {
            reason: BLOCKED_INPUT_REASON.to_owned(),
        }
    ));
    assert!(!is_blocked_input_result(
        &AIAgentActionResultType::DeniedByHook {
            reason: "rm is not allowed here".to_owned(),
        }
    ));
}

#[test]
fn the_blocked_input_result_is_compact_json() {
    let value: serde_json::Value = serde_json::from_str(BLOCKED_INPUT_TOOL_RESULT).unwrap();
    assert_eq!(value, serde_json::json!({ "status": "permission_denied" }));
    assert_eq!(BLOCKED_INPUT_TOOL_RESULT, value.to_string());
}
