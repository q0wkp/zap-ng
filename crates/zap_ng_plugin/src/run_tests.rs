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
