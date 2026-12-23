use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use futures::FutureExt as _;
use futures::channel::oneshot;
use regex::Regex;
use secret_redaction::set_user_and_enterprise_secret_regexes;
use serial_test::serial;
use warp_terminal::model::BlockId;
use warp_terminal::model::ansi::{Handler, PreexecValue};
use warpui::App;

use super::{PendingCommandStart, TerminalDriver, WaitingCommand};
use crate::ai::agent_sdk::driver::AgentDriverError;
use crate::terminal::event::BlockType;
use crate::terminal::input::CommandExecutionSource;
use crate::terminal::model::block::{BlockState, SerializedBlock};
use crate::terminal::view::{Event, ExecuteCommandEvent};
use crate::test_util::add_window_with_terminal;
use crate::test_util::terminal::{
    add_window_with_id_and_terminal, initialize_app_for_terminal_view,
};

#[test]
fn an_agent_view_host_command_leaves_the_input_visible_and_focused() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let (window_id, terminal_view) = add_window_with_id_and_terminal(&mut app, None);
        let input = terminal_view.read(&app, |terminal, _| terminal.input().clone());
        let editor_id = input.read(&app, |input, _| input.editor().id());
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));

        terminal_view.update(&mut app, |view, _| {
            let mut model = view.model.lock();
            let block = model.block_list_mut().active_block_mut();
            block.start();
            block.set_was_long_running(AtomicBool::new(true));
        });

        let command = "integration acp-bridge --launch-file launch.json";
        let _command = driver
            .update(&mut app, |driver, ctx| {
                driver.execute_agent_view_host_command(command, ctx)
            })
            .expect("the host command should be accepted");
        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(command_started_event(command));
        });

        assert!(
            terminal_view.read(&app, |view, _| {
                view.model
                    .lock()
                    .block_list()
                    .active_block()
                    .is_agent_view_command()
            }),
            "the running bridge should be marked as the conversation's host"
        );
        assert!(
            terminal_view.read(&app, |view, app| {
                view.is_input_box_visible(&view.model.lock(), app)
            }),
            "the conversation's input must stay visible while the harness runs"
        );
        assert!(
            !terminal_view.read(&app, |view, _| view.is_long_running()),
            "the harness must not be treated as a user long-running command"
        );
        assert_eq!(
            app.focused_view_id(window_id),
            Some(editor_id),
            "the conversation input must keep the keyboard while the harness runs"
        );
    });
}

/// Every command the harness driver runs is marked as the conversation's, not as a command the
/// person ran, so its block is not auto-attached to the agent's next request (and is not offered
/// as history or a command suggestion). Before this, only the bridge that hosts the harness was
/// marked; the auth preflight and the notices looked like commands the person had just run.
#[test]
fn a_harness_driver_command_is_not_a_user_command() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let (_, terminal_view) = add_window_with_id_and_terminal(&mut app, None);
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));

        terminal_view.update(&mut app, |view, _| {
            view.model
                .lock()
                .block_list_mut()
                .active_block_mut()
                .start();
        });

        let command = "claude auth status --json";
        let _command = driver
            .update(&mut app, |driver, ctx| driver.execute_command(command, ctx))
            .expect("the preflight command should be accepted");
        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(command_started_event(command));
        });

        terminal_view.update(&mut app, |view, _| {
            let model = view.model.lock();
            let block = model.block_list().active_block();
            assert!(
                block.is_agent_view_command(),
                "the preflight must be marked as the harness's command"
            );
            match BlockType::from(block) {
                BlockType::User(completed) => assert!(
                    completed.was_part_of_agent_interaction,
                    "the preflight must not be treated as a user command by context or suggestions"
                ),
                _ => panic!("the started block should be a user block"),
            }
        });
    });
}

#[test]
fn block_plaintext_exposes_continuation_prompt_until_preexec() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal_view = add_window_with_terminal(&mut app, None);
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));
        let block_id = terminal_view.update(&mut app, |view, _| {
            let mut model = view.model.lock();
            model.block_list_mut().active_block_mut().start();
            model.process_bytes("echo \"unterminated\r\ndquote> ");
            assert_eq!(
                model.block_list().active_block().state(),
                BlockState::BeforeExecution
            );
            model.active_block_id().clone()
        });

        assert_eq!(
            app.read(|ctx| driver.as_ref(ctx).block_output_plaintext(&block_id, ctx)),
            Some("echo \"unterminated\ndquote> ".to_owned())
        );

        terminal_view.update(&mut app, |view, _| {
            let mut model = view.model.lock();
            model.preexec(PreexecValue {
                command: "echo \"unterminated\"".to_owned(),
                session_id: None,
            });
            model.process_bytes("executed");
        });

        assert_eq!(
            app.read(|ctx| driver.as_ref(ctx).block_output_plaintext(&block_id, ctx)),
            Some("executed".to_owned())
        );
    });
}

// #[serial] because the secret regexes configured below are global state.
#[test]
#[serial]
fn shell_exit_fails_in_flight_and_subsequent_commands() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);

        // Configure a secret pattern (a GitHub classic PAT). In production
        // these are populated from the user's/enterprise's privacy settings
        // via CustomSecretRegexUpdater.
        set_user_and_enterprise_secret_regexes(
            [&Regex::new(r"\bghp_[A-Za-z0-9_]{36}\b").expect("pattern should compile")],
            std::iter::empty(),
        );

        let terminal_view = add_window_with_terminal(&mut app, None);
        let terminal_driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));

        // A command containing a secret matching the configured pattern. The
        // attributed command in the shell-exit error must have the token
        // redacted, since the error flows into error reports.
        let token = "ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghij";
        let submitted = format!("echo {token}");
        let expected_redacted = format!("echo {}", "*".repeat(token.len()));

        // Start a command (e.g. an environment setup command) so the driver
        // has an in-flight command waiting on the terminal session.
        let command_future = terminal_driver
            .update(&mut app, |driver, ctx| {
                driver.execute_command(&submitted, ctx)
            })
            .expect("command should be accepted before the shell exits");

        // The shell process dies (e.g. the command ran `exit 1`).
        terminal_view.update(&mut app, |_, ctx| ctx.emit(Event::Exited));

        // The in-flight command must resolve with the shell-exit error
        // instead of hanging forever, regardless of whether it had already
        // started executing. The error must name the (redacted) command that
        // was running when the shell died.
        let result = match command_future.await {
            Ok(handle) => handle.await,
            Err(error) => Err(error),
        };
        match &result {
            Err(AgentDriverError::SetupCommandExitedShell { command }) => {
                assert_eq!(command, &expected_redacted);
            }
            other => {
                panic!("in-flight command should fail with SetupCommandExitedShell, got {other:?}")
            }
        }

        // Any further command must fail fast with the same error, still
        // attributing the (redacted) command that killed the shell (not the
        // newly attempted one).
        let fail_fast = terminal_driver.update(&mut app, |driver, ctx| {
            driver.execute_command("echo again", ctx).err()
        });
        match &fail_fast {
            Some(AgentDriverError::SetupCommandExitedShell { command }) => {
                assert_eq!(command, &expected_redacted);
            }
            other => panic!(
                "commands after shell exit should fail fast with SetupCommandExitedShell, got {other:?}"
            ),
        }
    });
}

fn command_started_event(command: &str) -> Event {
    Event::ExecuteCommand(ExecuteCommandEvent {
        command: command.to_owned(),
        session_id: 123.into(),
        workflow_id: None,
        workflow_command: None,
        should_add_command_to_history: false,
        source: CommandExecutionSource::User,
    })
}

fn block_completed_event(id: BlockId, exit_code: i32) -> Event {
    Event::BlockCompleted {
        block: Arc::new(SerializedBlock {
            id,
            exit_code: exit_code.into(),
            did_execute: false,
            ..Default::default()
        }),
        is_local: true,
        save_for_restore: true,
    }
}

#[test]
fn block_completion_before_command_start_does_not_resolve_exit() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal_view = add_window_with_terminal(&mut app, None);
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));
        let command_future = driver
            .update(&mut app, |driver, ctx| {
                driver.execute_command("echo ready", ctx)
            })
            .expect("command should be accepted");

        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(block_completed_event(BlockId::new(), 0));
        });
        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(command_started_event("echo ready"));
        });
        let mut handle = command_future.await.expect("command should start");

        assert!((&mut handle).now_or_never().is_none());
    });
}

#[test]
fn matching_block_completion_resolves_exit_without_preexec() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal_view = add_window_with_terminal(&mut app, None);
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));
        let active_block_id =
            terminal_view.read(&app, |view, _| view.model.lock().active_block_id().clone());
        let command_future = driver
            .update(&mut app, |driver, ctx| driver.execute_command("false", ctx))
            .expect("command should be accepted");

        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(command_started_event("false"));
        });
        let handle = command_future.await.expect("command should start");
        assert_eq!(handle.block_id(), &active_block_id);

        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(block_completed_event(active_block_id, 17));
        });

        assert_eq!(handle.await.expect("command should finish").value(), 17);
    });
}

#[test]
fn unrelated_block_completion_after_command_start_does_not_resolve_exit() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal_view = add_window_with_terminal(&mut app, None);
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));
        let command_future = driver
            .update(&mut app, |driver, ctx| {
                driver.execute_command("echo ready", ctx)
            })
            .expect("command should be accepted");
        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(command_started_event("echo ready"));
        });
        let mut handle = command_future.await.expect("command should start");

        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(block_completed_event(BlockId::new(), 0));
        });

        assert!((&mut handle).now_or_never().is_none());
        let block_id = handle.block_id().clone();
        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(block_completed_event(block_id, 0));
        });
        assert_eq!(handle.await.expect("command should finish").value(), 0);
    });
}

#[test]
fn different_command_text_does_not_record_started_block() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal_view = add_window_with_terminal(&mut app, None);
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));
        let command_future = driver
            .update(&mut app, |driver, ctx| {
                driver.execute_command("echo ready", ctx)
            })
            .expect("command should be accepted");
        futures::pin_mut!(command_future);

        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(command_started_event("echo unrelated"));
        });

        assert!(command_future.as_mut().now_or_never().is_none());
        let active_block_id =
            terminal_view.read(&app, |view, _| view.model.lock().active_block_id().clone());
        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(block_completed_event(active_block_id, 0));
            ctx.emit(command_started_event("echo ready"));
        });
        let mut handle = command_future.await.expect("expected command should start");
        assert!((&mut handle).now_or_never().is_none());
    });
}

#[test]
fn shell_exit_fails_both_command_waiters() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal_view = add_window_with_terminal(&mut app, None);
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));
        let (start_tx, start_rx) = oneshot::channel();
        let (exit_tx, exit_rx) = oneshot::channel();
        driver.update(&mut app, |driver, _| {
            driver.pending_command_start = Some(PendingCommandStart {
                command: "echo ready".to_owned(),
                hosts_conversation: false,
                start_tx,
            });
            driver.waiting_command = Some(WaitingCommand {
                exit_tx,
                started_block_id: None,
            });
            driver.last_command = Some("echo ready".to_owned());
        });

        terminal_view.update(&mut app, |_, ctx| ctx.emit(Event::Exited));

        assert!(matches!(
            start_rx.await.expect("start waiter should receive an error"),
            Err(AgentDriverError::SetupCommandExitedShell { command }) if command == "echo ready"
        ));
        assert!(matches!(
            exit_rx.await.expect("exit waiter should receive an error"),
            Err(AgentDriverError::SetupCommandExitedShell { command }) if command == "echo ready"
        ));
    });
}

#[test]
fn a_notice_command_finishes_before_the_next_command_starts() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let terminal_view = add_window_with_terminal(&mut app, None);
        let driver =
            app.update(|ctx| TerminalDriver::create_from_existing_view(terminal_view.clone(), ctx));
        let active_block_id =
            terminal_view.read(&app, |view, _| view.model.lock().active_block_id().clone());

        let notice = driver
            .update(&mut app, |driver, ctx| {
                driver.execute_notice(
                    "echo 'a session notice'",
                    std::time::Duration::from_secs(10),
                    ctx,
                )
            })
            .expect("the notice command should be accepted");
        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(command_started_event("echo 'a session notice'"));
        });

        let mut notice = Box::pin(notice);
        assert!(
            (&mut notice).now_or_never().is_none(),
            "the notice must wait for its block to finish"
        );
        assert!(
            driver
                .update(&mut app, |driver, ctx| driver
                    .execute_command("echo next", ctx))
                .is_err(),
            "the next command must not start while the notice runs"
        );

        terminal_view.update(&mut app, |_, ctx| {
            ctx.emit(block_completed_event(active_block_id, 0));
        });
        notice.await.expect("the notice should finish");
        assert!(
            driver
                .update(&mut app, |driver, ctx| driver
                    .execute_command("echo next", ctx))
                .is_ok(),
            "the notice should release the command slot"
        );
    });
}

#[cfg(unix)]
#[test]
fn a_stuck_command_is_force_killed_without_touching_the_shell() {
    use super::process_group_to_force_kill;

    // The command's own process group is in the foreground: that is what the exit ladder kills.
    assert_eq!(process_group_to_force_kill(4242, 4000, true), Some(4242));
    // The shell itself is in the foreground, so there is no command left to kill.
    assert_eq!(process_group_to_force_kill(4000, 4000, true), None);
    // No command is running (the bridge already left); the shell must not be signalled.
    assert_eq!(process_group_to_force_kill(4242, 4000, false), None);
    // Defensive: never signal an invalid or the process-group-less id.
    assert_eq!(process_group_to_force_kill(0, 4000, true), None);
    assert_eq!(process_group_to_force_kill(1, 4000, true), None);
    assert_eq!(process_group_to_force_kill(-1, 4000, true), None);
}
