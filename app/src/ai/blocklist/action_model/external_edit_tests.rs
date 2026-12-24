// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use ai::diff_validation::V4AHunk;

use super::*;

fn replace(file: &str, search: &str, replace: &str) -> FileEdit {
    FileEdit::Edit(ParsedDiff::StrReplaceEdit {
        file: Some(file.to_owned()),
        search: Some(search.to_owned()).filter(|text| !text.is_empty()),
        replace: Some(replace.to_owned()).filter(|text| !text.is_empty()),
    })
}

fn change(old: &str, new: &str) -> (String, String) {
    (old.to_owned(), new.to_owned())
}

#[test]
fn the_ids_of_external_actions_tell_them_apart_and_suit_every_provider() {
    let id = new_external_action_id();
    assert!(id.len() <= 40, "{id}");
    assert!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    assert!(is_external_action(&AIAgentActionId::from(id)));
    for own in [
        "call_12",
        "toolu_01",
        "5a1e4c0e-6e6f-4a3b-9b53-0c62bd6d1c11",
    ] {
        assert!(!is_external_action(&AIAgentActionId::from(own.to_owned())));
    }
}

#[test]
fn every_file_is_listed_once_with_what_was_done_to_it() {
    let edits = [
        replace("/b.rs", "one", "1"),
        replace("/a.rs", "x", "y"),
        replace("/b.rs", "two", "2"),
        replace("/gone.rs", "old text", ""),
        replace("/huge.rs", "", ""),
        FileEdit::Edit(ParsedDiff::V4AEdit {
            file: Some("/from.rs".to_owned()),
            move_to: Some("/to.rs".to_owned()),
            hunks: vec![V4AHunk {
                change_context: Vec::new(),
                pre_context: String::new(),
                old: "a".to_owned(),
                new: "b".to_owned(),
                post_context: String::new(),
                line_data: None,
            }],
        }),
        FileEdit::Create {
            file: Some("/new.rs".to_owned()),
            content: Some("text".to_owned()),
            allow_overwrite: true,
        },
        FileEdit::Delete {
            file: Some("/gone.rs".to_owned()),
        },
    ];
    let file = |kind, path: &str, changes| ExternalFileEdit {
        kind,
        path: path.to_owned(),
        moved_from: (kind == ExternalEditKind::Moved).then(|| "/from.rs".to_owned()),
        changes,
    };
    assert_eq!(
        external_file_edits(&edits),
        [
            file(
                ExternalEditKind::Edited,
                "/b.rs",
                vec![change("one", "1"), change("two", "2")]
            ),
            file(ExternalEditKind::Edited, "/a.rs", vec![change("x", "y")]),
            file(
                ExternalEditKind::Deleted,
                "/gone.rs",
                vec![change("old text", "")]
            ),
            file(ExternalEditKind::Edited, "/huge.rs", Vec::new()),
            file(ExternalEditKind::Moved, "/to.rs", vec![change("a", "b")]),
            file(
                ExternalEditKind::Created,
                "/new.rs",
                vec![change("", "text")]
            ),
        ]
    );
}
