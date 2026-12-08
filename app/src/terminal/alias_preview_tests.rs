// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::terminal::model::session::SessionInfo;
use crate::terminal::model::session::command_executor::testing::TestCommandExecutor;

fn session(aliases: &[(&str, &str)]) -> Session {
    let aliases = HashMap::from_iter(
        aliases
            .iter()
            .map(|(alias, value)| ((*alias).into(), (*value).to_owned())),
    );
    Session::new(
        SessionInfo::new_for_test().with_aliases(aliases),
        Arc::new(TestCommandExecutor::default()),
    )
}

#[test]
fn expands_an_alias_and_keeps_its_arguments() {
    let session = session(&[("ll", "ls -alF")]);
    assert_eq!(
        expand_command_aliases("ll /tmp", &session).as_deref(),
        Some("ls -alF /tmp")
    );
}

#[test]
fn expands_every_command_of_a_line() {
    let session = session(&[("ll", "ls -alF"), ("gs", "git status")]);
    assert_eq!(
        expand_command_aliases("ll && echo ok; gs", &session).as_deref(),
        Some("ls -alF && echo ok; git status")
    );
}

#[test]
fn leaves_an_alias_in_argument_position_alone() {
    let session = session(&[("ll", "ls -alF")]);
    assert_eq!(expand_command_aliases("echo ll", &session), None);
}

#[test]
fn ignores_an_alias_that_starts_with_itself() {
    let session = session(&[("ls", "ls --color=auto")]);
    assert_eq!(expand_command_aliases("ls -l", &session), None);
}

#[test]
fn returns_none_without_aliases() {
    let session = session(&[]);
    assert_eq!(expand_command_aliases("ls -l", &session), None);
    assert_eq!(expand_command_aliases("", &session), None);
}

#[test]
fn expands_a_fish_abbreviation() {
    let mut info = SessionInfo::new_for_test();
    info = info.with_abbreviations(HashMap::from_iter([(
        "gco".into(),
        "git checkout".to_owned(),
    )]));
    let session = Session::new(info, Arc::new(TestCommandExecutor::default()));
    assert_eq!(
        expand_command_aliases("gco main", &session).as_deref(),
        Some("git checkout main")
    );
}
