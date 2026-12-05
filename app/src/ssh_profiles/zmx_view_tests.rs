// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::{age_text, details, DetailKind};
use crate::terminal::zmx::{Age, SessionInfo};

/// The time the tests take for now, in seconds since the Unix epoch.
const NOW: i64 = 1_800_000_000;

fn kinds_and_texts(session: &SessionInfo) -> Vec<(DetailKind, String)> {
    details(session, NOW, Some("/home/me"))
        .into_iter()
        .map(|detail| (detail.kind, detail.text))
        .collect()
}

#[test]
fn each_detail_is_its_own_element_in_a_fixed_order() {
    crate::i18n::init(Some("en"));
    let session = SessionInfo {
        name: "dev".into(),
        clients: Some(2),
        created: Some(NOW - 3 * 3600),
        cwd: Some("/home/me/src".into()),
        command: Some("vim notes".into()),
        foreground: Some("vim".into()),
        ..Default::default()
    };
    assert_eq!(
        kinds_and_texts(&session),
        vec![
            (DetailKind::Clients, "2 clients".to_string()),
            (DetailKind::Foreground, "vim".to_string()),
            (DetailKind::Directory, "~/src".to_string()),
            (DetailKind::Created, "3 h ago".to_string()),
        ]
    );
}

#[test]
fn the_command_stands_in_for_an_unknown_foreground_program() {
    crate::i18n::init(Some("en"));
    let session = SessionInfo {
        name: "build".into(),
        clients: Some(1),
        command: Some("make".into()),
        ..Default::default()
    };
    assert_eq!(
        kinds_and_texts(&session),
        vec![
            (DetailKind::Clients, "1 client".to_string()),
            (DetailKind::Command, "make".to_string()),
        ]
    );
}

#[test]
fn a_session_zmx_cannot_reach_says_only_that() {
    crate::i18n::init(Some("en"));
    let session = SessionInfo {
        name: "gone".into(),
        error: Some("Timeout".into()),
        ..Default::default()
    };
    let shown = kinds_and_texts(&session);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].0, DetailKind::Unreachable);
    assert_eq!(shown[0].1, "Not responding");
    let note = details(&session, 0, None).remove(0).note;
    assert!(note.is_some_and(|note| note.contains("Timeout")));
}

#[test]
fn ages_read_as_words() {
    crate::i18n::init(Some("en"));
    assert_eq!(age_text(Age::JustNow), "just now");
    assert_eq!(age_text(Age::Minutes(5)), "5 min ago");
    assert_eq!(age_text(Age::Days(2)), "2 d ago");
}
