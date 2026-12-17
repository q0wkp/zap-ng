// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warp_completer::completer::{
    Match, MatchStrategy, MatchedSuggestion, Priority, Suggestion, SuggestionResults,
    SuggestionType,
};
use warp_completer::meta::Span;

use super::{
    Candidate, PressAction, build_candidates, gray_index, press_action, takes_trailing_space,
    word_start,
};

const SEPARATORS: &[char] = &['/'];

fn spec_results(start: usize, end: usize, names: &[&str]) -> SuggestionResults {
    SuggestionResults {
        replacement_span: Span::new(start, end),
        suggestions: names
            .iter()
            .map(|name| {
                MatchedSuggestion::new(
                    Suggestion::with_same_display_and_replacement(
                        *name,
                        None,
                        SuggestionType::Argument,
                        Priority::default(),
                    ),
                    Match::Prefix {
                        is_case_sensitive: true,
                    },
                )
            })
            .collect(),
        match_strategy: MatchStrategy::Fuzzy,
    }
}

fn replacements(candidates: &[Candidate]) -> Vec<&str> {
    candidates
        .iter()
        .map(|candidate| candidate.replacement.as_str())
        .collect()
}

#[test]
fn word_start_is_after_the_last_whitespace() {
    assert_eq!(word_start(""), 0);
    assert_eq!(word_start("git"), 0);
    assert_eq!(word_start("git st"), 4);
    assert_eq!(word_start("git "), 4);
    assert_eq!(word_start("echo\u{3000}ab"), "echo\u{3000}".len());
}

#[test]
fn the_autosuggestion_comes_first_then_completions_in_the_engine_order() {
    let results = spec_results(4, 6, &["status", "stash"]);
    let candidates = build_candidates(
        "git st",
        true,
        Some("git stash pop"),
        Some(&results),
        SEPARATORS,
    );
    assert_eq!(replacements(&candidates), ["stash pop", "status", "stash"]);
    assert!(candidates[0].is_autosuggestion);
    assert!(
        candidates
            .iter()
            .all(|candidate| candidate.replacement_start == 4)
    );
}

#[test]
fn a_completion_leaving_the_autosuggestion_text_is_dropped() {
    let results = spec_results(4, 6, &["status", "stash"]);
    let candidates = build_candidates(
        "git st",
        true,
        Some("git status"),
        Some(&results),
        SEPARATORS,
    );
    assert_eq!(replacements(&candidates), ["status", "stash"]);
    assert!(candidates[0].is_autosuggestion);
}

#[test]
fn the_autosuggestion_exists_only_with_the_cursor_at_the_end() {
    let results = spec_results(4, 6, &["status"]);
    let candidates = build_candidates(
        "git st",
        false,
        Some("git stash pop"),
        Some(&results),
        SEPARATORS,
    );
    assert_eq!(replacements(&candidates), ["status"]);
}

#[test]
fn an_autosuggestion_that_does_not_go_on_from_the_text_is_ignored() {
    let candidates = build_candidates("git st", true, Some("ls -la"), None, SEPARATORS);
    assert!(candidates.is_empty());
    let candidates = build_candidates("git st", true, Some("git st"), None, SEPARATORS);
    assert!(candidates.is_empty());
}

#[test]
fn completions_of_another_case_come_last_and_are_never_gray() {
    let results = spec_results(5, 7, &["README", "readme.txt"]);
    let candidates = build_candidates("less re", true, None, Some(&results), SEPARATORS);
    assert_eq!(replacements(&candidates), ["readme.txt", "README"]);
    assert!(candidates[0].extends_typed);
    assert!(!candidates[1].extends_typed);
    assert_eq!(gray_index(&candidates, "less re"), Some(0));

    let only_other_case = spec_results(5, 7, &["README"]);
    let candidates = build_candidates("less re", true, None, Some(&only_other_case), SEPARATORS);
    assert_eq!(gray_index(&candidates, "less re"), None);
}

#[test]
fn without_completions_the_autosuggestion_replaces_from_the_word_start() {
    let candidates = build_candidates("git ch", true, Some("git checkout main"), None, SEPARATORS);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].replacement_start, 4);
    assert_eq!(candidates[0].replacement, "checkout main");
}

#[test]
fn the_gray_text_is_the_first_candidate_that_goes_on_past_the_typed_word() {
    // `status` is typed in full and is no candidate, so `status-all` is the gray text.
    let results = spec_results(4, 10, &["status", "status-all"]);
    let candidates = build_candidates("git status", true, None, Some(&results), SEPARATORS);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].replacement, "status-all");
    assert_eq!(gray_index(&candidates, "git status"), Some(0));
}

#[test]
fn press_at_the_end_follows_the_table() {
    let none = build_candidates("foo", true, None, None, SEPARATORS);
    assert_eq!(press_action(&none, "foo"), PressAction::Nothing);

    let one = build_candidates(
        "git st",
        true,
        None,
        Some(&spec_results(4, 6, &["status"])),
        SEPARATORS,
    );
    assert_eq!(press_action(&one, "git st"), PressAction::Accept(0));

    let several = build_candidates(
        "git st",
        true,
        None,
        Some(&spec_results(4, 6, &["status", "stash"])),
        SEPARATORS,
    );
    assert_eq!(
        press_action(&several, "git st"),
        PressAction::TakeGrayOrHold(0)
    );

    let autosuggestion_and_completion = build_candidates(
        "git st",
        true,
        Some("git stash pop"),
        Some(&spec_results(4, 6, &["status"])),
        SEPARATORS,
    );
    assert_eq!(
        press_action(&autosuggestion_and_completion, "git st"),
        PressAction::TakeGrayOrHold(0)
    );
}

#[test]
fn candidates_only_the_menu_shows_open_it() {
    let other_case = build_candidates(
        "less re",
        true,
        None,
        Some(&spec_results(5, 7, &["README"])),
        SEPARATORS,
    );
    assert_eq!(press_action(&other_case, "less re"), PressAction::OpenMenu);

    // `status` is typed in full; `STATUS` only matches in another case.
    let nothing_to_add = build_candidates(
        "git status",
        true,
        None,
        Some(&spec_results(4, 10, &["status", "STATUS"])),
        SEPARATORS,
    );
    assert_eq!(
        press_action(&nothing_to_add, "git status"),
        PressAction::OpenMenu
    );
}

#[test]
fn a_word_typed_in_full_is_no_candidate() {
    let typed = build_candidates(
        "git status",
        true,
        None,
        Some(&spec_results(4, 10, &["status"])),
        SEPARATORS,
    );
    assert!(typed.is_empty());
    assert_eq!(press_action(&typed, "git status"), PressAction::Nothing);
}

#[test]
fn a_space_follows_unless_a_path_or_value_goes_on() {
    assert!(takes_trailing_space("git status", '/'));
    assert!(!takes_trailing_space("cd src/", '/'));
    assert!(!takes_trailing_space("ls --color=", '/'));
    assert!(!takes_trailing_space("", '/'));
}
