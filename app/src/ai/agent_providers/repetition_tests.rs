// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

const PARAGRAPH: &str = "The configuration file is read once at start-up, and every value in it can be overridden from the command line when the program is launched.";

/// Feeds `text` in pieces of `piece` bytes, as a stream would, and reports whether the detector
/// fired at some point.
fn fires(detector: &mut RepetitionDetector, text: &str, piece: usize) -> bool {
    let mut fired = false;
    let mut rest = text;
    while !rest.is_empty() {
        let mut cut = piece.min(rest.len());
        while !rest.is_char_boundary(cut) {
            cut += 1;
        }
        fired |= detector.push_text(&rest[..cut]);
        rest = &rest[cut..];
    }
    fired
}

fn repeated(block: &str, times: usize) -> String {
    block.repeat(times)
}

#[test]
fn a_paragraph_repeated_without_end_is_caught() {
    let text = repeated(&format!("{PARAGRAPH}\n\n"), 20);
    assert!(fires(&mut RepetitionDetector::new(), &text, 7));
}

#[test]
fn a_group_of_paragraphs_repeated_in_order_is_caught() {
    let group = format!("First: {PARAGRAPH}\nSecond: {PARAGRAPH}\nThird: {PARAGRAPH}\n");
    assert!(fires(
        &mut RepetitionDetector::new(),
        &repeated(&group, 13),
        64
    ));
}

#[test]
fn eleven_repeats_are_not_enough() {
    let text = repeated(&format!("{PARAGRAPH}\n"), 11);
    assert!(!fires(&mut RepetitionDetector::new(), &text, 64));
}

#[test]
fn repeats_of_too_little_text_are_not_enough() {
    // 12 repeats of a 40-byte line are under 2 KiB; 60 repeats are over it.
    let line = "Checking the next item in the list now.\n";
    assert!(!fires(
        &mut RepetitionDetector::new(),
        &repeated(line, 12),
        64
    ));
    assert!(fires(
        &mut RepetitionDetector::new(),
        &repeated(line, 60),
        64
    ));
}

#[test]
fn varied_text_is_left_alone() {
    let text: String = (0..60)
        .map(|i| format!("Step {i}: {PARAGRAPH}\n"))
        .collect();
    assert!(!fires(&mut RepetitionDetector::new(), &text, 64));
}

#[test]
fn repeated_code_and_short_lines_do_not_count() {
    let fenced = format!("```\n{}```\n", repeated(&format!("{PARAGRAPH}\n"), 30));
    assert!(!fires(&mut RepetitionDetector::new(), &fenced, 64));

    let indented = repeated(&format!("    {PARAGRAPH}\n"), 30);
    assert!(!fires(&mut RepetitionDetector::new(), &indented, 64));

    let table_rules = repeated("| --- | --- |\n", 300);
    assert!(!fires(&mut RepetitionDetector::new(), &table_rules, 64));
}

#[test]
fn a_run_cannot_span_a_code_block() {
    let half = repeated(&format!("{PARAGRAPH}\n"), 8);
    let text = format!("{half}```\nlet x = 1;\n```\n{half}");
    assert!(!fires(&mut RepetitionDetector::new(), &text, 64));
}

#[test]
fn a_tool_call_starts_the_count_again() {
    let mut detector = RepetitionDetector::new();
    assert!(!fires(
        &mut detector,
        &repeated(&format!("{PARAGRAPH}\n"), 8),
        64
    ));
    detector.reset();
    assert!(!fires(
        &mut detector,
        &repeated(&format!("{PARAGRAPH}\n"), 8),
        64
    ));
}

#[test]
fn a_very_long_line_is_not_kept_or_counted() {
    let long_line = format!("{}\n", "word ".repeat(4000));
    assert!(!fires(
        &mut RepetitionDetector::new(),
        &repeated(&long_line, 14),
        1024
    ));
}
