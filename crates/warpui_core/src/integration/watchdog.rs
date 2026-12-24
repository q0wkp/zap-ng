// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Ends a test that runs past its limit, and says on standard error, which outlives the test's
//! directory and its log, which step it stood at. It runs on a thread of its own, so that a main
//! thread that hangs does not hold it up; where that thread hangs is printed on macOS. What the
//! test registered with [`at_test_end`] is then run, on another thread and for a while only.

use instant::{Duration, Instant};
use parking_lot::Mutex;

/// The exit status of a test that was ended at its limit.
const TIMEOUT_EXIT_CODE: i32 = 2;

/// The step that runs, and since when; `None` until the first one starts.
static CURRENT_STEP: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// How long what runs at the end of a test is given when the limit ends it.
const AT_END_WITHIN: Duration = Duration::from_secs(60);

/// What runs when the test ends, however the driver or the limit ends it.
static AT_END: Mutex<Vec<fn()>> = Mutex::new(Vec::new());

/// Has `clean_up` run when the test ends, after the test's own cleanup. When the limit ends the
/// test it runs on another thread, wherever the main thread is, even inside `clean_up`: it must
/// not wait for anything the main thread may hold, and must stand running twice at once.
pub fn at_test_end(clean_up: fn()) {
    AT_END.lock().push(clean_up);
}

/// Runs what [`at_test_end`] registered.
pub(super) fn run_at_end() {
    let registered = AT_END.lock().clone();
    for clean_up in registered {
        clean_up();
    }
}

/// Runs what [`at_test_end`] registered on a thread of its own, and waits for it no longer than
/// `within`. False when it was not done by then.
fn run_at_end_within(within: Duration) -> bool {
    let (done, wait) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("test-timeout-cleanup".to_string())
        .spawn(move || {
            run_at_end();
            let _ = done.send(());
        });
    spawned.is_ok() && wait.recv_timeout(within).is_ok()
}

/// A step starts: a test ended from now on stood at it.
pub(super) fn step_started(name: &str) {
    *CURRENT_STEP.lock() = Some((name.to_owned(), Instant::now()));
}

/// Ends the process `timeout` from now.
pub(super) fn start(test_name: &str, timeout: Duration) {
    let test_name = test_name.to_owned();
    let _ = std::thread::Builder::new()
        .name("test-timeout-watchdog".to_string())
        .spawn(move || {
            std::thread::sleep(timeout);
            let step = CURRENT_STEP.lock().clone();
            let message = timeout_message(
                &test_name,
                timeout,
                step.as_ref()
                    .map(|(name, started)| (name.as_str(), started.elapsed())),
            );
            log::warn!("{message}");
            eprintln!("\n{message}");
            #[cfg(target_os = "macos")]
            print_stacks();
            if !run_at_end_within(AT_END_WITHIN) {
                eprintln!("the test's cleanup was not done within {AT_END_WITHIN:?}");
            }
            std::process::exit(TIMEOUT_EXIT_CODE);
        });
}

fn timeout_message(test_name: &str, timeout: Duration, step: Option<(&str, Duration)>) -> String {
    let stood_at = match step {
        Some((name, running)) => {
            format!(
                "at the step '{name}', {}s after it started",
                running.as_secs()
            )
        }
        None => "before its first step".to_owned(),
    };
    format!(
        "Test {test_name} reached its limit of {}s {stood_at}; terminating...",
        timeout.as_secs()
    )
}

/// Prints what the threads are doing, the main thread first, as macOS's `sample` sees it.
#[cfg(target_os = "macos")]
fn print_stacks() {
    use std::process::Stdio;

    /// How long `sample` is given, and how much of its report is printed.
    const SAMPLE_WITHIN: Duration = Duration::from_secs(30);
    const LINES_PRINTED: usize = 400;

    let pid = std::process::id();
    let report = std::env::temp_dir().join(format!("integration-test-{pid}.sample.txt"));
    let sample = command::blocking::Command::new("/usr/bin/sample")
        .args([&pid.to_string(), "1", "-file"])
        .arg(&report)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut sample = match sample {
        Ok(sample) => sample,
        Err(error) => {
            eprintln!("could not sample the threads: {error}");
            return;
        }
    };
    let deadline = Instant::now() + SAMPLE_WITHIN;
    while matches!(sample.try_wait(), Ok(None)) {
        if Instant::now() >= deadline {
            let _ = sample.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    match std::fs::read_to_string(&report) {
        Ok(text) => {
            for line in text.lines().take(LINES_PRINTED) {
                eprintln!("{line}");
            }
        }
        Err(error) => eprintln!("could not read the threads' sample: {error}"),
    }
    let _ = std::fs::remove_file(&report);
}

#[cfg(test)]
#[path = "watchdog_tests.rs"]
mod tests;
