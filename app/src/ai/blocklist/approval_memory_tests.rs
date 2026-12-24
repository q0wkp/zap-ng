// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use cloud_object_models::ActionPermission;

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
fn file_reads_are_remembered_for_their_pane_until_forgotten() {
    let (pane, split) = (EntityId::new(), EntityId::new());
    let mut memory = ApprovalMemory::default();
    memory.remember_file_reads(pane);

    assert!(memory.remembers_file_reads(pane));
    assert!(!memory.remembers_file_reads(split));
    assert!(!memory.is_remembered(pane, &entry("rm .*")));

    memory.forget(pane);
    assert!(!memory.remembers_file_reads(pane));
}

#[test]
fn a_managed_or_sandboxed_read_permission_is_not_the_users() {
    let own = AiAutonomySettings::default();
    assert!(is_the_users_read_permission(&own, false));
    assert!(!is_the_users_read_permission(&own, true));

    for managed in [
        AiAutonomySettings {
            read_files_setting: Some(ActionPermission::AlwaysAsk),
            ..Default::default()
        },
        AiAutonomySettings {
            read_files_allowlist: Some(vec![PathBuf::from("/listed")]),
            ..Default::default()
        },
    ] {
        assert!(!is_the_users_read_permission(&managed, false));
    }
}

#[test]
fn a_file_card_is_checked_for_its_own_action_only() {
    let (first, second) = (
        AIAgentActionId::from("first".to_owned()),
        AIAgentActionId::from("second".to_owned()),
    );
    let mut choice = FileReadChoice::default();
    assert!(!choice.is_checked(&first));

    choice.toggle(&first);
    assert!(choice.is_checked(&first));
    assert!(!choice.is_checked(&second));

    choice.toggle(&first);
    assert!(!choice.is_checked(&first));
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
