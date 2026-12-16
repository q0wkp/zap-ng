// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Moving the shell of a local terminal into a zmx session: the steps run `cat` in the
//! terminal, move it into a session with the pane menu's Move into a zmx session, and type
//! into the pane that attached to it, so that the same `cat` answers.

use std::process::Stdio;
use std::time::Duration;

use command::blocking::Command;
use regex::Regex;
use warpui::integration::TestStep;
use warpui::{App, TypedActionView, WindowId, async_assert};

use super::ssh_profiles::test_zmx;
use super::terminal::{
    assert_active_block_command_for_single_terminal_in_tab,
    assert_active_block_output_for_single_terminal_in_tab,
    assert_long_running_block_executing_for_single_terminal_in_tab,
    wait_until_bootstrapped_single_pane_for_tab,
};
use super::view_getters::single_terminal_view_for_tab;
use crate::terminal::view::{ContextMenuAction, TerminalAction};

/// The program the steps move, and so the name of the session it gets.
pub const MOVED_PROGRAM: &str = "cat";

/// Whether the zmx first on the PATH takes over a terminal (`zmx create --pty-fd`).
pub fn zmx_takes_a_pty() -> bool {
    let Some(zmx) = test_zmx() else {
        return false;
    };
    Command::new(zmx)
        .arg("help")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).contains("--pty-fd"))
}

/// Runs zmx with `args` in the test's `ZMX_DIR`, outside any session.
pub fn run_zmx(args: &[&str]) -> Option<String> {
    let output = Command::new(test_zmx()?)
        .args(args)
        .env("ZMX_SESSION_PREFIX", "")
        .env_remove("ZMX_SESSION")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The number of clients zmx lists for the session `name`, if there is one.
fn zmx_clients(name: &str) -> Option<u32> {
    let listing = run_zmx(&["list"])?;
    let line = listing
        .lines()
        .find(|line| line.contains(&format!("name={name}\t")))?;
    line.split('\t')
        .find_map(|field| field.strip_prefix("clients="))
        .and_then(|count| count.parse().ok())
}

fn focus_terminal(app: &mut App, window_id: WindowId) {
    single_terminal_view_for_tab(app, window_id, 0).update(app, |_, ctx| ctx.focus_self());
}

/// Prints what the app logged about zmx, for a step that failed.
fn print_zmx_logs(_: &mut App, _: WindowId) -> warpui::integration::AssertionOutcome {
    if let Ok(path) = warp_logging::log_file_path() {
        let log = std::fs::read_to_string(&path).unwrap_or_default();
        eprintln!("--- the app's log about zmx ({}):", path.display());
        for line in log
            .lines()
            .filter(|line| line.to_lowercase().contains("zmx") || line.contains("PTY"))
        {
            eprintln!("{line}");
        }
    }
    warpui::integration::AssertionOutcome::failure("the step timed out".to_string())
}

/// Takes the picture `<tag>-<name>.png` of the window as it is.
fn shot(tag: &str, name: &str) -> TestStep {
    let file = format!("{tag}-{name}.png");
    TestStep::new(&format!("Screenshot {file}")).with_take_screenshot(file)
}

/// Types `text` and Enter into the program of the terminal, and waits for it to come back.
fn type_line(text: &'static str) -> [TestStep; 2] {
    [
        TestStep::new("Focus the terminal")
            .with_action(|app, window_id, _| focus_terminal(app, window_id)),
        type_and_wait(text),
    ]
}

fn type_and_wait(text: &'static str) -> TestStep {
    TestStep::new(&format!("Type '{text}' into {MOVED_PROGRAM}"))
        .with_input_string(text, Some(&["enter"]))
        .set_timeout(Duration::from_secs(20))
        .add_named_assertion(
            "the program answers",
            assert_active_block_output_for_single_terminal_in_tab(
                Regex::new(&format!("(?s){text}.*{text}")).expect("the pattern is valid"),
                0,
            ),
        )
}

/// Runs the program, moves it into a zmx session, and types into the pane that attached.
pub fn move_into_zmx_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = vec![
        wait_until_bootstrapped_single_pane_for_tab(0),
        TestStep::new(&format!("Run {MOVED_PROGRAM}"))
            .with_input_string(MOVED_PROGRAM, Some(&["enter"]))
            .set_timeout(Duration::from_secs(20))
            .add_named_assertion(
                "it runs",
                assert_long_running_block_executing_for_single_terminal_in_tab(true, 0),
            ),
    ];
    steps.extend(type_line("before"));
    steps.push(shot(tag, "zmx-move-01-running"));
    steps.push(
        TestStep::new("Move the shell into a zmx session")
            .with_action(|app, window_id, _| {
                single_terminal_view_for_tab(app, window_id, 0).update(app, |view, ctx| {
                    view.handle_action(
                        &TerminalAction::ContextMenu(ContextMenuAction::MoveIntoZmxSession),
                        ctx,
                    )
                });
            })
            .set_timeout(Duration::from_secs(60))
            .set_on_failure_handler("print the logs", print_zmx_logs)
            .add_named_assertion("zmx serves the program to one client", |_, _| {
                let clients = zmx_clients(MOVED_PROGRAM);
                async_assert!(
                    clients == Some(1),
                    "Expected the session {MOVED_PROGRAM} with one client, found {clients:?}"
                )
            })
            .add_named_assertion(
                "the pane attaches to it",
                assert_active_block_command_for_single_terminal_in_tab(
                    Regex::new(&format!("zmx attach {MOVED_PROGRAM}"))
                        .expect("the pattern is valid"),
                    0,
                ),
            )
            .set_post_step_pause(Duration::from_secs(2)),
    );
    steps.push(shot(tag, "zmx-move-02-attached"));
    steps.extend(type_line("after"));
    steps.push(shot(tag, "zmx-move-03-typed"));
    steps
}
