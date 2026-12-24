// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn list(entries: &[&str]) -> Vec<String> {
    entries.iter().map(ToString::to_string).collect()
}

fn lists(allow: &[&str], ask: &[&str]) -> CommandLists {
    CommandLists {
        allow: Some(list(allow)),
        ask: Some(list(ask)),
    }
}

#[test]
fn the_profiles_lists_are_united_in_order_without_duplicates() {
    let merged = merge_command_lists(
        &CommandLists::default(),
        &[
            lists(&["git status", "ls"], &["rm .*", "curl .*"]),
            lists(&["ls", "make test"], &["curl .*", "git push.*", "rm .*"]),
        ],
        &[],
    );
    assert_eq!(
        merged,
        lists(
            &["git status", "ls", "make test"],
            &["rm .*", "curl .*", "git push.*"]
        )
    );
}

#[test]
fn the_global_lists_keep_their_entries_and_come_first() {
    let merged = merge_command_lists(
        &lists(&["cargo test"], &["ssh .*", "rm .*"]),
        &[lists(&["ls", "cargo test"], &["rm .*", "curl .*"])],
        &[],
    );
    assert_eq!(
        merged,
        lists(&["cargo test", "ls"], &["ssh .*", "rm .*", "curl .*"])
    );
}

#[test]
fn a_built_in_entry_removed_from_every_profile_stays_removed() {
    let built_in = list(&["rm .*", "curl .*"]);
    let merged = merge_command_lists(
        &CommandLists::default(),
        &[lists(&[], &["curl .*"]), lists(&[], &["curl .*"])],
        &built_in,
    );
    assert_eq!(merged, lists(&[], &["curl .*"]));
}

#[test]
fn a_profile_without_an_ask_list_has_the_built_in_one() {
    let built_in = list(&["rm .*", "curl .*"]);
    let merged = merge_command_lists(
        &CommandLists::default(),
        &[
            lists(&[], &["git push.*"]),
            CommandLists {
                allow: None,
                ask: None,
            },
        ],
        &built_in,
    );
    assert_eq!(merged, lists(&[], &["git push.*", "rm .*", "curl .*"]));
}

#[test]
fn an_ask_list_emptied_by_the_user_stays_empty() {
    let merged = merge_command_lists(
        &CommandLists::default(),
        &[lists(&[], &[])],
        &list(&["rm .*"]),
    );
    assert_eq!(merged, lists(&[], &[]));
}

#[test]
fn without_profiles_nothing_is_added() {
    let built_in = list(&["rm .*"]);
    let global = lists(&["ls"], &["curl .*"]);
    assert_eq!(merge_command_lists(&global, &[], &built_in), global);
    assert_eq!(
        merge_command_lists(&CommandLists::default(), &[], &built_in),
        CommandLists::default()
    );
}
