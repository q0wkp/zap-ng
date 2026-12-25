// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::RefCell;

use super::*;

/// What is reported while `work` goes on.
fn reported(work: impl FnOnce(&Progress)) -> Vec<(u64, u64, String)> {
    let said = RefCell::new(Vec::new());
    let report = |done: u64, total: u64, step: &str| {
        said.borrow_mut().push((done, total, step.to_owned()));
    };
    work(&Progress::new(&report));
    said.take()
}

#[test]
fn a_report_is_made_once_it_makes_a_difference() {
    let said = reported(|progress| {
        progress.plan(1_000_000);
        progress.begin(FILES);
        (0..1_000_000).for_each(|_| progress.advance(1));
        progress.begin(SETTINGS);
        progress.begin(SETTINGS);
    });
    assert_eq!(said.len() as u64, 1 + FIGURES + 1);
    assert_eq!(
        said.last(),
        Some(&(1_000_000, 1_000_000, SETTINGS.to_owned()))
    );
}

#[test]
fn what_was_done_never_goes_back_nor_past_the_end() {
    let said = reported(|progress| {
        progress.plan(10);
        progress.begin(FILES);
        progress.reach(5);
        progress.reach(3);
        assert_eq!(progress.done(), 5);
        progress.advance(u64::MAX);
        assert_eq!(progress.done(), 10);
    });
    let done: Vec<u64> = said.iter().map(|(done, _, _)| *done).collect();
    assert_eq!(done, [0, 5, 10]);
}

#[test]
fn nothing_is_said_where_there_is_nothing_to_do() {
    assert_eq!(reported(|progress| progress.begin(FILES)), []);
}
