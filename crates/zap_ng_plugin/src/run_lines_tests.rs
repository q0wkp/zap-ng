// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

/// The texts of the lines kept of `texts`, once `secrets` were said to be some.
fn kept(texts: &[&str], secrets: &[&str]) -> Vec<String> {
    let texts_of = |lines: &RunLines| lines.lines.iter().map(|line| line.text.clone()).collect();
    let mut said_first = RunLines::default();
    secrets
        .iter()
        .for_each(|secret| said_first.keep_out(secret));
    let mut said_last = RunLines::default();
    for text in texts {
        said_first.push(Duration::ZERO, "INFO", text);
        said_last.push(Duration::ZERO, "INFO", text);
    }
    secrets.iter().for_each(|secret| said_last.keep_out(secret));
    let kept: Vec<String> = texts_of(&said_first);
    assert_eq!(kept, texts_of(&said_last));
    kept
}

#[test]
fn the_newest_lines_are_kept_within_a_limit() {
    let mut lines = RunLines::default();
    let text = "x".repeat(1000);
    for number in 0..1000 {
        lines.push(Duration::ZERO, "DEBUG", &format!("{number} {text}"));
    }
    assert!(lines.bytes <= MOST && lines.bytes > MOST - 2000);
    let shown = lines.to_string();
    assert!(shown.starts_with(&format!("({} older lines are left out)\n", lines.dropped)));
    assert!(shown.contains(&format!("DEBUG   999 {text}\n")));
    assert_eq!(shown.lines().count(), 1 + 1000 - lines.dropped);

    let mut lines = RunLines::default();
    lines.push(Duration::ZERO, "DEBUG", &"é".repeat(MOST_OF_A_LINE));
    assert!(lines.bytes <= MOST_OF_A_LINE + '…'.len_utf8());
}

#[test]
fn a_line_with_a_secret_is_left_out() {
    let texts = ["copied 3 files", "the password is hunter2!", "done"];
    assert_eq!(kept(&texts, &["hunter2!"]), [texts[0], LEFT_OUT, texts[2]]);
    assert_eq!(kept(&["pin 12", "2 files"], &["12"]), [LEFT_OUT, "2 files"]);
    assert_eq!(kept(&texts, &["", " \n"]), texts);
}

#[test]
fn a_line_with_a_part_of_a_secret_is_left_out() {
    let key =
        "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADAN\nBgkqhkiG9w0B\n-----END PRIVATE KEY-----\n";
    assert_eq!(
        kept(&["read BgkqhkiG9w0B", "read a key"], &[key]),
        [LEFT_OUT, "read a key"]
    );
    let keys = r#"{"openai": {"keys": ["sk-abc\"def", 3]}, "on": true}"#;
    assert_eq!(
        kept(
            &[
                r#"wrote "sk-abc\"def""#,
                "the keys of openai",
                "sk-abc\"def",
                keys
            ],
            &[keys]
        ),
        [LEFT_OUT, "the keys of openai", LEFT_OUT, LEFT_OUT]
    );
}
