// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The steps that disconnect a session as its user does: by a click on Disconnect in the
//! toolbar's More menu and an answer to the question, and by Stop reconnecting while an
//! attempt runs. What is typed after an answer is typed with no click before it, so that it
//! arrives only where the keys really are.

use std::cell::Cell;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use command::blocking::Command;
use instant::Instant;
use warpui::integration::{AssertionOutcome, TestStep};
use warpui::{App, WindowId, async_assert};
use zap_ng_ssh_manager::profiles::{SessionState, TypedKind};

use super::network::{network_down, network_up};
use super::step::{first_view, press, shot, toolbar, type_text};
use super::typed::{
    TEST_ZMX_SESSION, attach_test_zmx_steps, open_profile_steps, print_logs, run_and_wait_open,
    sshd_directory, sshd_port, test_zmx_clients, typed_command, with_session,
};
use crate::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab;
use crate::integration_testing::view_getters::workspace_view;
use crate::integration_testing::workspace::press_native_modal_button;
use crate::ssh_profiles::SshSessionToolbar;
use crate::ssh_profiles::session_toolbar::{MORE_BUTTON_POSITION_ID, SshSessionToolbarAction};
use crate::terminal::TerminalView;

/// The buttons of the question, in their order.
const CONFIRM: usize = 0;
const CANCEL: usize = 1;

/// How long nothing may connect again: longer than the first three waits before an attempt,
/// 1, 2 and 4 seconds.
const NOTHING_CONNECTS_FOR: Duration = Duration::from_secs(9);

fn is_drawn(app: &App, window_id: WindowId, position: &str) -> bool {
    app.presenter(window_id).is_some_and(|presenter| {
        presenter
            .borrow()
            .position_cache()
            .get_position(position)
            .is_some()
    })
}

fn question_is_open(app: &mut App, window_id: WindowId) -> bool {
    let workspace = workspace_view(app, window_id);
    app.read(|ctx| workspace.as_ref(ctx).is_native_quit_modal_open(ctx))
}

/// Opens the toolbar's More menu and clicks Disconnect in it, up to the question on the
/// screen. The pictures of both are taken as `<tag>-<name>-..`.
fn ask_to_disconnect(tag: &str, name: &str) -> Vec<TestStep> {
    let disconnect = crate::t!("ssh-profiles-session-disconnect");
    let entry = disconnect.clone();
    vec![
        TestStep::new("Wait for the toolbar's More button")
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion("the button is drawn", |app, window_id| {
                async_assert!(
                    is_drawn(app, window_id, MORE_BUTTON_POSITION_ID),
                    "Expected the toolbar to have its More button"
                )
            }),
        TestStep::new("Click the More button")
            .with_click_on_saved_position(MORE_BUTTON_POSITION_ID)
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion("the menu offers Disconnect", move |app, window_id| {
                let open = first_view::<SshSessionToolbar>(app, window_id)
                    .is_some_and(|toolbar| app.read(|ctx| toolbar.as_ref(ctx).more_is_open()));
                let drawn = is_drawn(app, window_id, &entry);
                async_assert!(
                    open && drawn,
                    "Expected the menu with Disconnect, found it open {open}, drawn {drawn}"
                )
            })
            // The menu is placed by its button in the frame after.
            .set_post_step_pause(Duration::from_millis(350)),
        shot(tag, &format!("{name}-menu")),
        TestStep::new("Click Disconnect")
            .with_click_on_saved_position(disconnect)
            .set_timeout(Duration::from_secs(10))
            .add_named_assertion("the question is on the screen", |app, window_id| {
                async_assert!(
                    question_is_open(app, window_id),
                    "Expected Disconnect to ask first"
                )
            })
            .set_post_step_pause(Duration::from_millis(350)),
        shot(tag, &format!("{name}-question")),
    ]
}

/// Answers the question by a key, as [`press_native_modal_button`] does by a button.
fn answer_by_key(key: &str) -> TestStep {
    press(&[key]).add_named_assertion("the question is gone", |app, window_id| {
        async_assert!(
            !question_is_open(app, window_id),
            "Expected the key to answer the question"
        )
    })
}

/// Types a command line, where the keys are, that writes to `file` whether the shell reading
/// it is one the test's sshd started, and waits for the shell `remote` names to have run it.
/// The shell's own `SSH_CONNECTION` tells by the sshd's port: the test itself may run in an
/// ssh session.
fn command_runs_in_shell(file: &str, remote: bool) -> Vec<TestStep> {
    let path = sshd_directory().join(file);
    let line = format!("echo on $SSH_CONNECTION > {}", path.display());
    let port = format!(" {}", sshd_port());
    vec![
        type_text(&line),
        press(&["enter"]),
        TestStep::new(&format!("See where the command that writes {file} ran"))
            .set_timeout(Duration::from_secs(15))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("the right shell ran it", move |_, _| {
                let written = std::fs::read_to_string(&path).ok();
                let ran_in = written.as_deref().filter(|text| text.starts_with("on"));
                async_assert!(
                    ran_in.is_some_and(|text| text.trim_end().ends_with(&port) == remote),
                    "Expected the command to run in the shell on this side of ssh or the other \
                     (remote: {remote}), found {written:?}"
                )
            }),
    ]
}

/// Waits until the session's ssh has ended, nothing is to connect again, and the terminal in
/// front has its prompt back.
fn wait_disconnected() -> TestStep {
    TestStep::new("Wait for the tab to be back at its local shell")
        .set_timeout(Duration::from_secs(15))
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("the session is over", |app, window_id| {
            let left = still_followed(app, window_id);
            async_assert!(
                left.is_none(),
                "Expected the session to be over and nothing to connect again, found {left:?}"
            )
        })
        .add_named_assertion("the terminal runs nothing", |app, window_id| {
            let workspace = workspace_view(app, window_id);
            let runs = app.read(|ctx| {
                let panes = workspace.as_ref(ctx).active_tab_pane_group().as_ref(ctx);
                panes
                    .terminal_view_from_pane_id(panes.focused_pane_id(ctx), ctx)
                    .map(|terminal| terminal.as_ref(ctx).is_long_running())
            });
            async_assert!(
                runs == Some(false),
                "Expected the tab to stay with its terminal at a prompt, found {runs:?}"
            )
        })
}

/// What of a session goes on or would connect again; `None` for one that is over for good. A
/// typed ssh that is over is not followed at all, a profile's session stays with its tab.
fn still_followed(app: &mut App, window_id: WindowId) -> Option<String> {
    with_session(app, window_id, |session| {
        let session = session?;
        let over = !session.is_running()
            && session.state() == SessionState::Closed
            && session.retry().is_none()
            && !session.offers_reconnect();
        (!over).then(|| {
            format!(
                "{:?}, running {}, attempt {:?}, the next key connects {}",
                session.state(),
                session.is_running(),
                session.retry(),
                session.offers_reconnect()
            )
        })
    })
}

/// How many connections the test's sshd has let in.
fn logins() -> usize {
    std::fs::read_to_string(sshd_directory().join("sshd.log"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("Accepted publickey"))
        .count()
}

/// Watches for [`NOTHING_CONNECTS_FOR`] that no attempt begins and the sshd lets nobody in.
fn nothing_connects_again() -> TestStep {
    let began = Cell::new(None::<(Instant, usize)>);
    TestStep::new("See that nothing connects again")
        .set_timeout(NOTHING_CONNECTS_FOR * 3)
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("nothing connects again", move |app, window_id| {
            let (since, logins_then) = began.get().unwrap_or_else(|| {
                let now = (Instant::now(), logins());
                began.set(Some(now));
                now
            });
            if logins_then == 0 {
                return AssertionOutcome::immediate_failure(
                    "the sshd's log names no login, so it could not show another".to_owned(),
                );
            }
            let (left, logins) = (still_followed(app, window_id), logins());
            if left.is_some() || logins != logins_then {
                return AssertionOutcome::immediate_failure(format!(
                    "Expected nothing to connect again, found {left:?} and {logins} logins \
                     after {logins_then}"
                ));
            }
            async_assert!(
                since.elapsed() >= NOTHING_CONNECTS_FOR,
                "still watching whether anything connects again"
            )
        })
}

/// In an open session with no zmx: Cancel leaves it, with the keys, and Disconnect leaves
/// the tab at its local shell, with the keys and nothing connecting again.
fn cancel_then_disconnect_steps(tag: &str, name: &str) -> Vec<TestStep> {
    let mut steps = ask_to_disconnect(tag, &format!("{name}-01"));
    steps.push(press_native_modal_button(CANCEL));
    steps.extend(command_runs_in_shell("after-cancel", true));
    steps.push(shot(tag, &format!("{name}-02-cancelled")));
    steps.extend(ask_to_disconnect(tag, &format!("{name}-03")));
    steps.push(press_native_modal_button(CONFIRM));
    steps.push(wait_disconnected());
    steps.extend(command_runs_in_shell("after-disconnect", false));
    steps.push(nothing_connects_again());
    steps.push(shot(tag, &format!("{name}-04-disconnected")));
    steps
}

/// Disconnect in a tab opened from a profile.
pub fn profile_disconnect_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = open_profile_steps(false);
    steps.extend(cancel_then_disconnect_steps(tag, "profile-disconnect"));
    steps
}

/// Disconnect in a tab whose `ssh` was typed into the local shell.
pub fn typed_disconnect_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = vec![wait_until_bootstrapped_single_pane_for_tab(0)];
    steps.extend(run_and_wait_open(typed_command("", ""), TypedKind::Shell));
    steps.extend(cancel_then_disconnect_steps(tag, "typed-disconnect"));
    steps
}

/// The file the program in the zmx session writes every byte it reads to.
fn recorded_input() -> PathBuf {
    sshd_directory().join("keys")
}

/// The file that holds the process id of that program.
fn recorder_pid() -> PathBuf {
    sshd_directory().join("pid")
}

fn recorder_runs() -> bool {
    let Ok(pid) = std::fs::read_to_string(recorder_pid()) else {
        return false;
    };
    !pid.trim().is_empty()
        && Command::new("kill")
            .args(["-0", pid.trim()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}

/// Checks that the program in the zmx session runs and was given `input` and nothing else.
fn recorder_was_given(input: &'static str) -> TestStep {
    TestStep::new(&format!("See that the program was given {input:?} alone"))
        .set_timeout(Duration::from_secs(10))
        .set_on_failure_handler("print the logs", print_logs)
        .add_named_assertion("the program runs with that input", move |_, _| {
            let (runs, given) = (
                recorder_runs(),
                std::fs::read_to_string(recorded_input()).ok(),
            );
            async_assert!(
                runs && given.as_deref() == Some(input),
                "Expected the program to run and to have read {input:?}, found it running \
                 {runs}, with {given:?}"
            )
        })
}

/// Disconnect in a zmx session on the host, where a program records every key it is given:
/// the program runs on and was given nothing, and its zmx session stays. The question is
/// answered by Escape first and then by Enter, which the program would record too.
pub fn typed_zmx_disconnect_steps(tag: &str) -> Vec<TestStep> {
    let mut steps = attach_test_zmx_steps(tag, false);
    steps.extend([
        TestStep::new("Run a program that records its keys")
            .with_action(|app, window_id, _| {
                // Raw, so that a control key is input like any other and none waits for Enter.
                let command = format!(
                    "sh -c 'stty raw -echo; echo $$ > {}; exec cat > {}'",
                    recorder_pid().display(),
                    recorded_input().display()
                );
                if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                    terminal.update(app, |view, ctx| {
                        view.execute_command_or_set_pending(&command, ctx);
                    });
                }
            })
            .set_timeout(Duration::from_secs(20))
            .add_named_assertion("the program has the terminal", |app, window_id| {
                let has_terminal = first_view::<TerminalView>(app, window_id)
                    .is_some_and(|terminal| app.read(|ctx| terminal.as_ref(ctx).is_long_running()));
                async_assert!(has_terminal, "Expected the program to run in the session")
            }),
        recorder_was_given(""),
        TestStep::new("Focus the terminal").with_action(|app, window_id, _| {
            if let Some(terminal) = first_view::<TerminalView>(app, window_id) {
                terminal.update(app, |_, ctx| ctx.focus_self());
            }
        }),
        type_text("before"),
        recorder_was_given("before"),
    ]);
    steps.extend(ask_to_disconnect(tag, "zmx-disconnect-01"));
    steps.push(answer_by_key("escape"));
    steps.push(type_text("after"));
    steps.push(recorder_was_given("beforeafter"));
    steps.extend(ask_to_disconnect(tag, "zmx-disconnect-02"));
    steps.push(answer_by_key("enter"));
    steps.push(wait_disconnected());
    steps.push(
        TestStep::new("Wait for the zmx session to be left")
            .set_timeout(Duration::from_secs(15))
            .add_named_assertion("the zmx session is there with no client", |_, _| {
                let clients = test_zmx_clients(TEST_ZMX_SESSION);
                async_assert!(
                    clients == Some(0),
                    "Expected zmx to list the session with no client, found {clients:?}"
                )
            }),
    );
    steps.extend(command_runs_in_shell("after-disconnect", false));
    steps.push(nothing_connects_again());
    // What was typed since went to the local shell.
    steps.push(recorder_was_given("beforeafter"));
    steps.push(shot(tag, "zmx-disconnect-03-disconnected"));
    steps
}

/// Stop reconnecting while an attempt runs: the network goes down, so that the attempt hangs
/// until its connect timeout, and is up again once the attempt was stopped, so that any
/// other attempt would open.
pub(super) fn stop_during_attempt_steps(tag: &str, name: &str) -> Vec<TestStep> {
    let mut steps = vec![
        network_down(),
        TestStep::new("Wait for an attempt to run")
            .set_timeout(Duration::from_secs(30))
            .set_on_failure_handler("print the logs", print_logs)
            .add_named_assertion("an attempt runs", |app, window_id| {
                let seen = with_session(app, window_id, |session| {
                    session.map(|session| (session.is_running(), session.retry()))
                });
                async_assert!(
                    matches!(seen, Some((true, Some(_)))),
                    "Expected an attempt to connect again to run, found {seen:?}"
                )
            }),
        toolbar(
            "Stop reconnecting",
            SshSessionToolbarAction::StopReconnecting,
        ),
        wait_disconnected(),
        network_up(),
    ];
    steps.extend(command_runs_in_shell("after-stop", false));
    steps.push(nothing_connects_again());
    steps.push(shot(tag, name));
    steps
}
