// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::Cell;

use zap_ng_plugin::Origin;

use super::*;
use crate::plugins::tests::plugin;

/// A shell script in the place of the small window, which has `drawing_limit` to draw.
fn window(script: &str, drawing_limit: Duration) -> Result<Window> {
    let mut command = Command::new("sh");
    command.args(["-c", script]);
    Window::start(command, drawing_limit)
}

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(500);

/// What became of a call that ends only when it is stopped, or after five seconds.
struct Outcome {
    stopped: bool,
    openings: usize,
    watched: Watched,
}

/// Runs such a call and shows it in windows made of `script`. The plugin does not respond after
/// `patience`, and a window that draws nothing has failed after `drawing_limit`.
fn shown_in(script: &str, patience: Duration, drawing_limit: Duration) -> Outcome {
    shown_while(script, patience, drawing_limit, |_| {})
}

/// The same with a call that does `work` over and over.
fn shown_while(
    script: &str,
    patience: Duration,
    drawing_limit: Duration,
    work: impl Fn(&Run),
) -> Outcome {
    let run = Run::with_patience(patience);
    let openings = std::sync::atomic::AtomicUsize::new(0);
    let call = || {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            if run.is_stop_requested() {
                return true;
            }
            work(&run);
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    };
    let (stopped, watched) = follow_with(&run, call, |ended| {
        show(&run, &ended, &str::to_owned, || {
            openings.fetch_add(1, Ordering::Relaxed);
            window(script, drawing_limit)
        })
    });
    assert_eq!(run.state(), RunState::Ended);
    Outcome {
        stopped,
        openings: openings.into_inner(),
        watched,
    }
}

#[test]
fn stop_in_the_window_and_closing_it_stop_the_plugin() {
    for script in ["echo drawn; echo stop; cat", "echo drawn; exit 0"] {
        let outcome = shown_in(script, LONG, LONG);
        assert!(outcome.stopped && outcome.openings == 1);
        // That was the user, and is no failure.
        assert!(outcome.watched.given_up.is_none() && outcome.watched.failed_windows.is_empty());
    }
}

#[test]
fn without_a_window_a_plugin_that_gives_signs_of_life_goes_on() {
    let script = "echo drawn; echo no display >&2; exit 3";
    let outcome = shown_while(script, SHORT, LONG, Run::note_sign);
    assert!(!outcome.stopped && outcome.openings == 2);
    assert!(outcome.watched.given_up.is_none());
    assert_eq!(
        outcome.watched.failed_windows,
        ["exit status: 3\n    no display"; 2]
    );
}

#[test]
fn without_a_window_a_plugin_that_does_not_respond_is_stopped() {
    let outcome = shown_in("exit 1", SHORT, LONG);
    assert!(outcome.stopped && outcome.openings == 2);
    let given_up = outcome.watched.given_up.unwrap();
    assert!(given_up.silent_for >= SHORT && given_up.after >= given_up.silent_for);
}

#[test]
fn a_window_that_never_draws_has_failed() {
    let outcome = shown_in("echo starting >&2; exec cat", SHORT, SHORT);
    assert!(outcome.stopped && outcome.openings == 2);
    assert!(outcome.watched.given_up.is_some());
    assert_eq!(
        outcome.watched.failed_windows,
        ["it drew nothing within 0 s\n    starting"; 2]
    );
}

#[test]
fn a_plugin_that_does_not_respond_is_left_to_the_user_while_the_window_is_open() {
    let directory = tempfile::tempdir().unwrap();
    let told = directory.path().join("told");
    let script = format!("echo drawn; cat > '{}'", told.display());
    let outcome = shown_in(&script, SHORT, LONG);
    assert!(!outcome.stopped && outcome.openings == 1);
    assert!(outcome.watched.given_up.is_none());
    assert_eq!(
        std::fs::read_to_string(told).unwrap(),
        "running\nnot-responding\n"
    );
}

#[test]
fn a_window_that_opens_at_the_second_attempt_leaves_the_plugin_to_the_user() {
    let directory = tempfile::tempdir().unwrap();
    let mark = directory.path().join("opened");
    let mark = mark.display();
    let script = format!("test -e '{mark}' || {{ touch '{mark}'; exit 1; }}; echo drawn; cat");
    let outcome = shown_in(&script, SHORT, LONG);
    assert!(!outcome.stopped && outcome.openings == 2);
    assert_eq!(outcome.watched.failed_windows.len(), 1);
}

#[test]
fn news_is_read_as_it_was_written() {
    let progress = |fraction, step: &str| {
        News::Progress(Progress {
            fraction,
            step: step.to_owned(),
        })
    };
    for news in [
        News::Running,
        News::NotResponding,
        progress(None, ""),
        progress(Some(0.123), "正在复制文件…"),
        progress(Some(1.), "Copying files…"),
    ] {
        assert_eq!(News::of_line(&news.line()), Some(news));
    }
    assert_eq!(
        News::of_line(&progress(None, "one\ntwo").line()),
        Some(progress(None, "one two"))
    );
    assert_eq!(News::of_line("something else"), None);
}

#[test]
fn the_end_of_what_a_window_wrote_is_kept() {
    let script = "i=0; while [ $i -lt 400 ]; do echo \"line $i of many\" >&2; i=$((i+1)); done";
    let mut window = window(script, LONG).unwrap();
    let _ = window.process.wait();
    let last = window.output.last();
    assert!(last.len() < 3 * KEPT_OUTPUT);
    assert!(last.ends_with("line 399 of many") && !last.contains("line 1 "));
}

#[test]
fn a_call_that_is_done_in_a_moment_opens_no_window() {
    let run = Run::default();
    let plugin = plugin("probe", "name = \"Probe\"", Origin::Bundled);
    let started = Instant::now();
    let opened = Cell::new(false);
    follow(
        Follow::Terminal,
        Task::Migration,
        &plugin,
        "migrate",
        &run,
        || opened.set(true),
    );
    assert!(opened.get() && started.elapsed() < DELAY);
}
