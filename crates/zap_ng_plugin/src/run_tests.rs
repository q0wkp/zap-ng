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
