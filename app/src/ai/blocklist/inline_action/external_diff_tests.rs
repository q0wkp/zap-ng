// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

/// Applies the deltas the way the diff view reads them: lines counted from 1, the end left out.
fn applied(old_text: &str, deltas: &[DiffDelta]) -> String {
    let lines: Vec<&str> = old_text.split_inclusive('\n').collect();
    let mut result = String::new();
    let mut next = 0;
    for delta in deltas {
        let range = &delta.replacement_line_range;
        result.push_str(&lines[next..range.start - 1].concat());
        result.push_str(&delta.insertion);
        next = range.end - 1;
    }
    result.push_str(&lines[next..].concat());
    result
}

#[test]
fn deltas_turn_the_old_text_into_the_new_one() {
    for (old, new) in [
        ("a\nb\nc\n", "a\nx\nc\n"),
        ("a\nb\nc\n", "a\nc\n"),
        ("a\nc\n", "a\nb\nc\n"),
        ("a\n", "z\na\nb\n"),
        ("a", "b"),
        ("a\n", ""),
        ("", "a\n"),
    ] {
        assert_eq!(applied(old, &line_deltas(old, new)), new, "{old:?}");
    }
    assert!(line_deltas("a\n", "a\n").is_empty());
}

#[test]
fn only_the_changed_places_of_a_long_text_are_shown() {
    let old: String = (1..=100).map(|line| format!("{line}\n")).collect();
    let new = old.replace("\n20\n", "\ntwenty\n").replace("\n80\n", "\n");
    assert_eq!(
        hunks(&old, &new),
        [
            (
                "17\n18\n19\n20\n21\n22\n23\n".to_owned(),
                "17\n18\n19\ntwenty\n21\n22\n23\n".to_owned()
            ),
            (
                "77\n78\n79\n80\n81\n82\n83\n".to_owned(),
                "77\n78\n79\n81\n82\n83\n".to_owned()
            ),
        ]
    );
}

#[test]
fn only_changed_lines_are_counted() {
    assert_eq!(line_counts("a\nb\nc\n", "a\nx\ny\nc\n"), (2, 1));
    assert_eq!(line_counts("", "a\nb"), (2, 0));
    assert_eq!(line_counts("a\nb\n", ""), (0, 2));
    assert_eq!(line_counts("a\n", "a\n"), (0, 0));
}
