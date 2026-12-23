// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn entry(pattern: &str) -> AgentModeCommandExecutionPredicate {
    AgentModeCommandExecutionPredicate::new_regex(pattern).unwrap()
}

#[test]
fn an_entry_is_remembered_for_its_pane_until_forgotten() {
    let (pane, split) = (EntityId::new(), EntityId::new());
    let mut memory = ApprovalMemory::default();
    memory.remember(pane, [entry("rm .*"), entry("rm .*")]);

    assert!(memory.is_remembered(pane, &entry("rm .*")));
    assert!(!memory.is_remembered(pane, &entry("git push.*")));
    assert!(!memory.is_remembered(split, &entry("rm .*")));

    memory.forget(pane);
    assert!(!memory.is_remembered(pane, &entry("rm .*")));
}

#[test]
fn every_entry_a_command_line_matches_is_found() {
    let list = [entry("rm .*"), entry("git push.*"), entry("curl .*")];
    let matched = |command: &str| {
        matching_entries(&list, command, EscapeChar::Backslash)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(matched("rm a.txt"), ["rm .*"]);
    assert_eq!(
        matched("FORCE=1 rm a.txt && git push"),
        ["rm .*", "git push.*"]
    );
    assert!(matched("ls").is_empty());
    assert!(matching_entries(&[], "rm a.txt", EscapeChar::Backslash).is_empty());
}
