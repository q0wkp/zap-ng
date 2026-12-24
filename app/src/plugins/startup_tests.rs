// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::Cell;

use super::*;

/// A shell script in the place of the small window.
fn window(script: &str) -> Result<Window> {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    Window::start(command)
}

/// Runs a call that ends only when it is stopped, for five seconds at most, and shows it in
/// windows made of `script`. Returns whether it was stopped, and how many windows opened.
fn stopped_by(script: &str, patience: Duration) -> (bool, usize) {
    let run = Run::with_patience(patience);
    let openings = std::sync::atomic::AtomicUsize::new(0);
    let call = || {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            if run.is_stop_requested() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    };
    let stopped = follow_with(&run, call, |ended| {
        show(&run, &ended, || {
            openings.fetch_add(1, Ordering::Relaxed);
            window(script)
        })
    });
    assert_eq!(run.state(), RunState::Ended);
    (stopped, openings.into_inner())
}

const LONG: Duration = Duration::from_secs(60);

#[test]
fn stop_in_the_window_and_closing_it_stop_the_plugin() {
    assert_eq!(stopped_by("echo stop; cat", LONG), (true, 1));
    assert_eq!(stopped_by("exit 0", LONG), (true, 1));
}

#[test]
fn a_window_that_crashes_is_opened_again_and_stops_nothing_by_itself() {
    assert_eq!(stopped_by("exit 1", LONG), (false, 2));
}

#[test]
fn a_plugin_that_hangs_without_a_window_is_stopped() {
    assert_eq!(stopped_by("exit 1", Duration::from_millis(500)), (true, 2));
}

#[test]
fn a_plugin_that_hangs_is_left_to_the_user_while_the_window_is_open() {
    let directory = tempfile::tempdir().unwrap();
    let told = directory.path().join("told");
    let script = format!("cat > '{}'", told.display());
    assert_eq!(stopped_by(&script, Duration::from_millis(500)), (false, 1));
    assert_eq!(
        std::fs::read_to_string(told).unwrap(),
        "running\nnot-responding\n"
    );
}

#[test]
fn a_call_that_is_done_in_a_moment_opens_no_window() {
    let run = Run::default();
    let started = Instant::now();
    let opened = Cell::new(false);
    follow(
        Follow::Terminal,
        Task::Migration,
        &String::new,
        &run,
        || opened.set(true),
    );
    assert!(opened.get() && started.elapsed() < DELAY);
}
