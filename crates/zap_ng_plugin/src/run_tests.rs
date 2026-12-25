// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

const PATIENCE: Duration = Duration::from_millis(100);

#[test]
fn a_call_without_a_sign_of_life_is_not_responding_until_the_next_one() {
    let run = Run::with_patience(PATIENCE);
    assert_eq!(run.state(), RunState::Running);
    std::thread::sleep(PATIENCE * 2);
    assert_eq!(run.state(), RunState::NotResponding);
    run.note_sign();
    assert_eq!(run.state(), RunState::Running);
    run.end();
    std::thread::sleep(PATIENCE * 2);
    assert_eq!(run.state(), RunState::Ended);
}

#[test]
fn the_time_spent_waiting_is_not_held_against_the_plugin() {
    let run = Run::with_patience(PATIENCE);
    let first = run.wait();
    let second = run.wait();
    std::thread::sleep(PATIENCE * 2);
    drop(first);
    std::thread::sleep(PATIENCE * 2);
    assert_eq!(run.state(), RunState::Running);
    drop(second);
    assert_eq!(run.state(), RunState::Running);
    std::thread::sleep(PATIENCE * 2);
    assert_eq!(run.state(), RunState::NotResponding);
}

#[test]
fn a_call_is_over_its_memory_limit_only_past_it() {
    let run = Run::default();
    assert_eq!(run.note_memory(usize::MAX), Ok(()));
    assert_eq!(run.peak_memory(), usize::MAX);

    let run = Run::default();
    run.limit_memory(Some(100));
    assert_eq!(run.note_memory(100), Ok(()));
    assert_eq!(run.note_memory(50), Ok(()));
    assert!(!run.is_over_memory_limit());
    assert_eq!(run.note_memory(101), Err(OverMemoryLimit));
    assert!(run.is_over_memory_limit());
    assert!(run.is_stop_requested());
    assert_eq!(run.peak_memory(), 100);
}

#[test]
fn what_must_be_done_whole_is_done_over_the_limit_too() {
    let run = Run::default();
    run.limit_memory(Some(100));
    run.hold(true);
    assert_eq!(run.note_memory(101), Ok(()));
    assert!(run.is_over_memory_limit());
    assert!(run.is_stop_requested());
}

#[test]
fn a_call_the_user_stopped_is_not_over_its_memory_limit() {
    let run = Run::default();
    run.limit_memory(Some(100));
    run.stop();
    assert_eq!(run.note_memory(101), Err(OverMemoryLimit));
    assert!(!run.is_over_memory_limit());
}

#[test]
fn the_progress_shown_never_goes_back_and_is_never_whole() {
    let run = Run::default();
    assert_eq!(run.progress(), None);
    let after = |done, total| {
        run.note_progress(done, total, "files");
        run.progress().unwrap().fraction
    };
    assert_eq!(after(0, 0), None);
    assert_eq!(after(1, 4), Some(0.25));
    assert_eq!(after(1, 2), Some(0.5));
    assert_eq!(after(1, 4), Some(0.5));
    assert_eq!(after(0, 0), Some(0.5));
    assert_eq!(after(4, 4), Some(MOST_WHILE_RUNNING));
    assert_eq!(after(u64::MAX, 1), Some(MOST_WHILE_RUNNING));
}

#[test]
fn saying_how_far_it_is_is_a_sign_of_life() {
    let run = Run::with_patience(PATIENCE);
    std::thread::sleep(PATIENCE * 2);
    assert_eq!(run.state(), RunState::NotResponding);
    run.note_progress(1, 2, "files");
    assert_eq!(run.state(), RunState::Running);
}

#[test]
fn a_step_is_one_short_line_without_secrets() {
    let run = Run::default();
    let step = |step: &str| {
        run.note_progress(0, 1, step);
        run.progress().unwrap().step
    };
    assert_eq!(step("one\ntwo"), "one two");
    assert_eq!(step(&"é".repeat(200)), "é".repeat(STEP_LENGTH));
    run.keep_out("hunter2!");
    assert_eq!(step("hunter2!"), "");
    assert!(!run.lines().to_string().contains("hunter2!"));
}

#[test]
fn a_plugin_that_ends_as_it_is_stopped_did_not_crash() {
    let run = Run::default();
    run.note_crash();
    assert!(run.has_crashed());
    let run = Run::default();
    run.stop();
    run.note_crash();
    assert!(!run.has_crashed());
}
