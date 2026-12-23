// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: added tests that the pager wrapper's closing token sits on its own line for each shell; renamed the Warp and Zap names to ZapNG.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use ai::agent::action::AIAgentActionType;
use ai::agent::action_result::{AIAgentActionResultType, RequestCommandOutputResult};
use ai_types::{AIConversationId, TaskId};
use async_channel::unbounded;
use futures::channel::oneshot;
use parking_lot::FairMutex;
use warp_terminal::model::ansi::{ExitShellValue, Handler as _, InitShellValue, SSHValue};
use warp_terminal::model::{BlockId, BlockIndex};
use warpui::{App, EntityId};

use super::super::{AnyActionExecution, ExecuteActionInput};
use super::{BlockSelector, ShellCommandExecutor, ShellCommandExecutorEvent, *};
use crate::ai::agent::AIAgentAction;
use crate::terminal::event::{BlockMetadataReceivedEvent, BlockWorkingDirectoryUpdatedEvent};
use crate::terminal::model::block::{BlockMetadata, BlockState, CURSOR_MARKER};
use crate::terminal::model::session::Sessions;
use crate::terminal::model::session::active_session::ActiveSession;
use crate::terminal::model::terminal_model::TerminalModel;
use crate::terminal::model_events::{ModelEvent, ModelEventDispatcher};
use crate::test_util::terminal::initialize_app_for_terminal_view;

#[test]
fn terminal_busy_does_not_write_or_cancel_the_running_command() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let sessions = app.add_model(|_| Sessions::new_for_test());
        let (_tx, rx) = unbounded();
        let dispatcher = app.add_model(|ctx| ModelEventDispatcher::new(rx, sessions.clone(), ctx));
        let active_session =
            app.add_model(|ctx| ActiveSession::new(sessions, dispatcher.clone(), ctx));
        let model = Arc::new(FairMutex::new(TerminalModel::mock(None, None)));
        model.lock().simulate_long_running_block("lint", "working");
        let block_id = model.lock().active_block_id().clone();
        let executor = app.add_model(|ctx| {
            ShellCommandExecutor::new(
                active_session,
                model.clone(),
                &dispatcher,
                EntityId::new(),
                ctx,
            )
        });
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        app.update(|ctx| {
            ctx.subscribe_to_model(&executor, move |_, event: &ShellCommandExecutorEvent, _| {
                observed.borrow_mut().push(event.clone());
            });
        });
        let action = AIAgentAction {
            id: "new-command".to_owned().into(),
            task_id: TaskId::new("root".into()),
            requires_result: true,
            action: AIAgentActionType::RequestCommandOutput {
                command: "ls".into(),
                is_read_only: Some(true),
                is_risky: Some(false),
                wait_until_completion: true,
                uses_pager: None,
                rationale: None,
                citations: vec![],
            },
        };
        let execution: AnyActionExecution = executor.update(&mut app, |executor, ctx| {
            executor
                .execute(
                    ExecuteActionInput {
                        action: &action,
                        conversation_id: AIConversationId::new(),
                    },
                    ctx,
                )
                .into()
        });
        let AnyActionExecution::Sync(result) = execution else {
            panic!("busy terminal must synchronously return an error");
        };
        assert!(
            matches!(&result, AIAgentActionResultType::RequestCommandOutput(
            RequestCommandOutputResult::TerminalBusy { block_id: active, command }
        ) if active == &block_id && command == "ls")
        );
        assert!(result.should_trigger_request_upon_completion());
        assert!(!result.is_cancelled());
        assert!(events.borrow().is_empty());
        model
            .lock()
            .block_list_mut()
            .set_active_conversation_context(AIConversationId::new(), false, false);
        let displaced: AnyActionExecution = executor.update(&mut app, |executor, ctx| {
            executor
                .execute(
                    ExecuteActionInput {
                        action: &action,
                        conversation_id: AIConversationId::new(),
                    },
                    ctx,
                )
                .into()
        });
        assert!(matches!(
            displaced,
            AnyActionExecution::Sync(AIAgentActionResultType::RequestCommandOutput(
                RequestCommandOutputResult::CancelledBeforeExecution,
            ),)
        ));
        assert!(events.borrow().is_empty());
        model
            .lock()
            .block_list_mut()
            .clear_active_conversation_context();
        {
            let model = model.lock();
            assert_eq!(model.active_block_id(), &block_id);
            assert!(model.block_list().active_block().is_executing());
        }
        model.lock().finish_block();
        let execution: AnyActionExecution = executor.update(&mut app, |executor, ctx| {
            executor
                .execute(
                    ExecuteActionInput {
                        action: &action,
                        conversation_id: AIConversationId::new(),
                    },
                    ctx,
                )
                .into()
        });
        assert!(matches!(execution, AnyActionExecution::Async { .. }));
        assert!(matches!(events.borrow().as_slice(),
            [ShellCommandExecutorEvent::ExecuteCommand { command, .. }] if command == "ls"));
    });
}

#[test]
fn polling_snapshot_exposes_continuation_prompt_and_cursor() {
    App::test((), |mut app| async move {
        let sessions = app.add_model(|_| Sessions::new_for_test());
        let (_tx, rx) = unbounded();
        let dispatcher = app.add_model(|ctx| ModelEventDispatcher::new(rx, sessions.clone(), ctx));
        let active_session =
            app.add_model(|ctx| ActiveSession::new(sessions, dispatcher.clone(), ctx));
        let model = Arc::new(FairMutex::new(TerminalModel::mock(None, None)));
        let block_id = {
            let mut model = model.lock();
            model.block_list_mut().active_block_mut().start();
            model.process_bytes("echo \"unterminated\r\ndquote> ");
            assert_eq!(
                model.block_list().active_block().state(),
                BlockState::BeforeExecution
            );
            model.active_block_id().clone()
        };
        let executor = app.add_model(|ctx| {
            ShellCommandExecutor::new(active_session, model, &dispatcher, EntityId::new(), ctx)
        });

        let action = AIAgentAction {
            id: "read-output".to_owned().into(),
            task_id: TaskId::new("root".into()),
            requires_result: true,
            action: AIAgentActionType::ReadShellCommandOutput {
                block_id,
                delay: Some(ShellCommandDelay::Duration(Duration::ZERO)),
            },
        };

        let execution: AnyActionExecution = executor.update(&mut app, |executor, ctx| {
            executor
                .execute(
                    ExecuteActionInput {
                        action: &action,
                        conversation_id: AIConversationId::new(),
                    },
                    ctx,
                )
                .into()
        });
        let AnyActionExecution::Async {
            execute_future,
            on_complete,
        } = execution
        else {
            panic!("polling an incomplete quote must wait for a snapshot");
        };
        let snapshot = execute_future.await;
        let result = app.update(|ctx| on_complete(snapshot, ctx));

        let AIAgentActionResultType::ReadShellCommandOutput(
            ReadShellCommandOutputResult::LongRunningCommandSnapshot {
                grid_contents,
                cursor,
                ..
            },
        ) = result
        else {
            panic!("an incomplete quote must produce a long-running snapshot");
        };
        assert_eq!(grid_contents, "echo \"unterminated\ndquote> <|cursor|>");
        assert_eq!(cursor, CURSOR_MARKER);
    });
}

#[test]
fn control_handback_snapshot_exposes_continuation_prompt_and_cursor() {
    App::test((), |mut app| async move {
        let sessions = app.add_model(|_| Sessions::new_for_test());
        let (_tx, rx) = unbounded();
        let dispatcher = app.add_model(|ctx| ModelEventDispatcher::new(rx, sessions.clone(), ctx));
        let active_session =
            app.add_model(|ctx| ActiveSession::new(sessions, dispatcher.clone(), ctx));
        let model = Arc::new(FairMutex::new(TerminalModel::mock(None, None)));
        {
            let mut model = model.lock();
            model.block_list_mut().active_block_mut().start();
            model.process_bytes("echo \"unterminated\r\ndquote> ");
            model
                .block_list_mut()
                .active_block_mut()
                .set_was_long_running(true.into());
            assert_eq!(
                model.block_list().active_block().state(),
                BlockState::BeforeExecution
            );
        }
        let executor = app.add_model(|ctx| {
            ShellCommandExecutor::new(active_session, model, &dispatcher, EntityId::new(), ctx)
        });
        let action = AIAgentAction {
            id: "transfer-control".to_owned().into(),
            task_id: TaskId::new("root".into()),
            requires_result: true,
            action: AIAgentActionType::TransferShellCommandControlToUser {
                reason: "Complete the unterminated quote".to_owned(),
            },
        };
        let execution: AnyActionExecution = executor.update(&mut app, |executor, ctx| {
            executor
                .execute(
                    ExecuteActionInput {
                        action: &action,
                        conversation_id: AIConversationId::new(),
                    },
                    ctx,
                )
                .into()
        });
        let AnyActionExecution::Async {
            execute_future,
            on_complete,
        } = execution
        else {
            panic!("control transfer must wait for handback");
        };

        executor.update(&mut app, |executor, _| {
            executor.notify_control_handed_back()
        });
        let snapshot = execute_future.await;
        let result = app.update(|ctx| on_complete(snapshot, ctx));

        let AIAgentActionResultType::TransferShellCommandControlToUser(
            TransferShellCommandControlToUserResult::Snapshot {
                grid_contents,
                cursor,
                ..
            },
        ) = result
        else {
            panic!("handing back an incomplete quote must produce a snapshot");
        };
        assert_eq!(grid_contents, "echo \"unterminated\ndquote> <|cursor|>");
        assert_eq!(cursor, CURSOR_MARKER);
    });
}

#[test]
fn detects_interactive_session_commands_across_platforms() {
    for command in [
        "ssh root@example.com",
        "command ssh localhost",
        "ssh.exe -p 2222 root@example.com",
        "/usr/bin/ssh host",
        r#""C:\Windows\System32\OpenSSH\ssh.exe" -p 22 host"#,
        r#"& "C:\Program Files\OpenSSH\ssh.exe" host"#,
        "warp_run_generator_command 42 'ssh host'",
        " warp_run_generator_command 42 'ssh host'",
        "ZapNG-Run-GeneratorCommand 42 'ssh host' -ErrorAction Ignore",
        r#"warp_run_generator_command 42 '"C:\Windows\System32\OpenSSH\ssh.exe" host'"#,
        "gcloud compute ssh --zone us-west1-a my-instance",
        "eb ssh --profile my-profile my-env",
        "doctl compute ssh --region nyc1 my-droplet",
        "mosh root@example.com",
        "sftp root@example.com",
        "telnet example.com",
    ] {
        assert!(command_starts_non_terminating_session(command), "{command}");
    }
}

#[test]
fn does_not_detect_unrelated_or_non_interactive_ssh_commands() {
    for command in [
        "",
        "echo ssh",
        "git status",
        "ssh-add-key",
        "ssh -T user@host",
        "ssh -v user@host -W localhost:22",
        "ssh user@host ls",
        "ssh.exe user@host ls",
        r#""C:\Windows\System32\OpenSSH\ssh.exe" user@host ls"#,
        r#"& "C:\Program Files\OpenSSH\ssh.exe" user@host ls"#,
        "warp_run_generator_command 42 'ssh user@host ls'",
        "ZapNG-Run-GeneratorCommand 42 'git status' -ErrorAction Ignore",
        "rsync myfile.txt ssh://user@server.com",
        // 右引号后还粘着字符,故意拒绝 tokenize,避免被错切成 `ssh`
        // 然后通过 `ssh hello-world` 误判为交互会话。
        r#""ssh"hello-world"#,
        // 未闭合的引号同样拒绝 tokenize。
        r#""ssh hello world"#,
    ] {
        assert!(
            !command_starts_non_terminating_session(command),
            "{command}"
        );
    }
}

#[test]
fn shortens_on_completion_delay_for_interactive_sessions() {
    assert_eq!(
        effective_read_shell_command_delay("ssh host", Some(ShellCommandDelay::OnCompletion)),
        ActionResultDelay::OnCompletion {
            timeout: ShellCommandExecutor::MAX_WAIT_DURATION
        }
    );
    assert_eq!(
        effective_read_shell_command_delay(
            r#"& "C:\Program Files\OpenSSH\ssh.exe" host"#,
            Some(ShellCommandDelay::OnCompletion)
        ),
        ActionResultDelay::OnCompletion {
            timeout: ShellCommandExecutor::MAX_WAIT_DURATION
        }
    );
    assert_eq!(
        effective_read_shell_command_delay(
            "warp_run_generator_command 42 'ssh host'",
            Some(ShellCommandDelay::OnCompletion)
        ),
        ActionResultDelay::OnCompletion {
            timeout: ShellCommandExecutor::MAX_WAIT_DURATION
        }
    );
    assert_eq!(
        effective_read_shell_command_delay("mosh host", None),
        ActionResultDelay::OnCompletion {
            timeout: ShellCommandExecutor::MAX_WAIT_DURATION
        }
    );
}

#[test]
fn preserves_explicit_or_non_interactive_read_delays() {
    assert_eq!(
        effective_read_shell_command_delay(
            "ssh host",
            Some(ShellCommandDelay::Duration(Duration::from_secs(8)))
        ),
        ActionResultDelay::Duration(Duration::from_secs(8))
    );
    assert_eq!(
        effective_read_shell_command_delay("git status", Some(ShellCommandDelay::OnCompletion)),
        ActionResultDelay::OnCompletion {
            timeout: ShellCommandExecutor::MAX_AGENT_DELAY_DURATION
        }
    );
    assert_eq!(
        effective_read_shell_command_delay("git status", None),
        ActionResultDelay::Default
    );
}

#[test]
fn requested_command_wait_until_completion_does_not_use_snapshot_timeout() {
    assert_eq!(
        action_result_delay_for_requested_command(true),
        ActionResultDelay::UntilCompletion
    );
    assert_eq!(
        action_result_delay_for_requested_command(false),
        ActionResultDelay::Default
    );
}

#[test]
fn preemption_logic_covers_until_completion_timeout() {
    use ActionResultDelay::{Default, Duration as DurationDelay, OnCompletion, UntilCompletion};
    use WakeReason::*;

    // BlockFinished 从不抢占 —— 它是“命令真正完成”的信号。
    assert!(!compute_is_preempted(BlockFinished, UntilCompletion));
    assert!(!compute_is_preempted(BlockFinished, Default));
    assert!(!compute_is_preempted(
        BlockFinished,
        OnCompletion {
            timeout: Duration::from_secs(1)
        }
    ));

    // A stalled command has not finished either.
    assert!(compute_is_preempted(Stalled, UntilCompletion));

    // ForceRefresh 总是抢占,与 delay 无关。
    assert!(compute_is_preempted(ForceRefresh, UntilCompletion));
    assert!(compute_is_preempted(ForceRefresh, Default));

    // Timeout + OnCompletion / UntilCompletion 是抢占。
    assert!(compute_is_preempted(
        Timeout,
        OnCompletion {
            timeout: Duration::from_secs(1)
        }
    ));
    // #138: pager 卡死兜底超时必须被标记为抢占,避免 server 误解为“命令完成”。
    assert!(compute_is_preempted(Timeout, UntilCompletion));

    // Timeout + Default / Duration 不是抢占 —— agent 本来就预期会拿到中间快照。
    assert!(!compute_is_preempted(Timeout, Default));
    assert!(!compute_is_preempted(
        Timeout,
        DurationDelay(Duration::from_secs(1))
    ));
}

#[test]
fn waiting_until_completion_is_capped_as_every_agent_wait() {
    assert_eq!(
        ShellCommandExecutor::UNTIL_COMPLETION_STALL_POLICY.max_wait,
        ShellCommandExecutor::MAX_AGENT_DELAY_DURATION
    );
    assert_eq!(
        ShellCommandExecutor::MAX_AGENT_DELAY_DURATION,
        Duration::from_secs(120)
    );
}

/// An executor whose terminal runs a command, waited on with `policy`.
fn executor_waiting_with(
    app: &mut App,
    policy: StallPolicy,
    prepare: impl FnOnce(&mut TerminalModel),
) -> (ModelHandle<ShellCommandExecutor>, BlockId) {
    let sessions = app.add_model(|_| Sessions::new_for_test());
    let (_tx, rx) = unbounded();
    let dispatcher = app.add_model(|ctx| ModelEventDispatcher::new(rx, sessions.clone(), ctx));
    let active_session = app.add_model(|ctx| ActiveSession::new(sessions, dispatcher.clone(), ctx));
    let model = Arc::new(FairMutex::new(TerminalModel::mock(None, None)));
    let block_id = {
        let mut model = model.lock();
        prepare(&mut model);
        model.active_block_id().clone()
    };
    let executor = app.add_model(|ctx| {
        let mut executor =
            ShellCommandExecutor::new(active_session, model, &dispatcher, EntityId::new(), ctx);
        executor.stall_policy = policy;
        executor
    });
    (executor, block_id)
}

/// Thresholds short enough for a test; a wait that ends for another reason than the one under
/// test would take `SLOW`.
const SLOW: Duration = Duration::from_secs(20);
const QUICK: Duration = Duration::from_millis(40);

fn quick_policy() -> StallPolicy {
    StallPolicy {
        check_interval: Duration::from_millis(5),
        alt_screen_grace: SLOW,
        quiet_period: SLOW,
        max_wait: SLOW,
    }
}

async fn wait_until_completion(
    app: &mut App,
    executor: &ModelHandle<ShellCommandExecutor>,
    block_id: BlockId,
) -> (ActionResult, Duration) {
    let started = std::time::Instant::now();
    let wait = executor.update(app, |executor, ctx| {
        executor.action_result_future(
            BlockSelector::Id(block_id),
            ActionResultDelay::UntilCompletion,
            ctx,
        )
    });
    let result = wait.await;
    (result, started.elapsed())
}

#[test]
fn waiting_until_completion_returns_a_snapshot_of_a_full_screen_program() {
    App::test((), |mut app| async move {
        let policy = StallPolicy {
            alt_screen_grace: QUICK,
            ..quick_policy()
        };
        let (executor, block_id) = executor_waiting_with(&mut app, policy, |model| {
            model.simulate_long_running_block("vim notes.txt", "");
            model.enter_alt_screen(true);
        });

        let (result, elapsed) = wait_until_completion(&mut app, &executor, block_id).await;

        assert!(elapsed < SLOW / 2, "the wait took {elapsed:?}");
        assert!(matches!(
            result,
            ActionResult::LongRunningCommandSnapshot {
                is_alt_screen_active: true,
                is_preempted: true,
                ..
            }
        ));
    });
}

#[test]
fn waiting_until_completion_returns_a_snapshot_of_a_command_gone_quiet() {
    App::test((), |mut app| async move {
        let policy = StallPolicy {
            quiet_period: QUICK,
            ..quick_policy()
        };
        let (executor, block_id) = executor_waiting_with(&mut app, policy, |model| {
            model.simulate_long_running_block("sudo make install", "Password: ");
        });

        let (result, elapsed) = wait_until_completion(&mut app, &executor, block_id).await;

        assert!(elapsed < SLOW / 2, "the wait took {elapsed:?}");
        let ActionResult::LongRunningCommandSnapshot {
            grid_contents,
            is_alt_screen_active: false,
            is_preempted: true,
            ..
        } = result
        else {
            panic!("a command waiting for input must come back as a snapshot");
        };
        assert!(grid_contents.contains("Password: "), "{grid_contents:?}");
    });
}

#[test]
fn waiting_until_completion_ends_at_the_cap_for_a_command_that_keeps_going() {
    App::test((), |mut app| async move {
        let policy = StallPolicy {
            max_wait: QUICK,
            ..quick_policy()
        };
        let (executor, block_id) = executor_waiting_with(&mut app, policy, |model| {
            model.simulate_long_running_block("npm run dev", "listening");
        });

        let (result, elapsed) = wait_until_completion(&mut app, &executor, block_id).await;

        assert!(elapsed >= QUICK, "the wait took {elapsed:?}");
        assert!(elapsed < SLOW / 2, "the wait took {elapsed:?}");
        assert!(matches!(
            result,
            ActionResult::LongRunningCommandSnapshot {
                is_preempted: true,
                ..
            }
        ));
    });
}

/// The model polls a command that came back as a snapshot; that must not ask the user each time.
#[test]
fn polling_a_running_command_needs_no_approval() {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let (executor, block_id) = executor_waiting_with(&mut app, quick_policy(), |model| {
            model.simulate_long_running_block("cargo build", "Compiling");
        });
        let action = AIAgentAction {
            id: "poll".to_owned().into(),
            task_id: TaskId::new("root".into()),
            requires_result: true,
            action: AIAgentActionType::ReadShellCommandOutput {
                block_id,
                delay: Some(ShellCommandDelay::OnCompletion),
            },
        };

        let autoexecutes = executor.update(&mut app, |executor, ctx| {
            executor.should_autoexecute(
                ExecuteActionInput {
                    action: &action,
                    conversation_id: AIConversationId::new(),
                },
                ctx,
            )
        });

        assert!(autoexecutes);
    });
}

const ALL_SHELL_TYPES: [ShellType; 4] = [
    ShellType::Bash,
    ShellType::Zsh,
    ShellType::Fish,
    ShellType::PowerShell,
];

/// The last line of a wrapped command, which must be the scope's closing token alone.
fn closing_line(shell_type: ShellType, command: &str) -> String {
    let wrapped = wrap_command_without_pager(Some(shell_type), command);
    wrapped.lines().last().unwrap_or_default().to_owned()
}

fn closing_token(shell_type: ShellType) -> &'static str {
    match shell_type {
        ShellType::Bash | ShellType::Zsh => ")",
        ShellType::Fish => "end",
        ShellType::PowerShell => "}",
    }
}

#[test]
fn pager_wrapper_keeps_a_plain_command_on_one_line() {
    assert_eq!(
        wrap_command_without_pager(Some(ShellType::Bash), "cargo check"),
        format!("({POSIX_NO_PAGER_PRELUDE}; cargo check)")
    );
    assert_eq!(
        wrap_command_without_pager(Some(ShellType::Zsh), "cargo check"),
        format!("({POSIX_NO_PAGER_PRELUDE}; cargo check)")
    );
    assert_eq!(
        wrap_command_without_pager(Some(ShellType::Fish), "cargo check"),
        format!("begin; {FISH_NO_PAGER_PRELUDE}; cargo check; end")
    );
    assert_eq!(
        wrap_command_without_pager(Some(ShellType::PowerShell), "cargo check"),
        format!("& {{ {POWERSHELL_NO_PAGER_PRELUDE}; cargo check }}")
    );
}

#[test]
fn pager_wrapper_closes_after_a_trailing_comment() {
    for command in [
        "git status # what changed",
        "echo start\necho done # trailing comment",
    ] {
        for shell_type in ALL_SHELL_TYPES {
            let wrapped = wrap_command_without_pager(Some(shell_type), command);
            assert!(wrapped.contains(command), "{shell_type:?}: {wrapped}");
            assert_eq!(
                closing_line(shell_type, command),
                closing_token(shell_type),
                "{shell_type:?}: {wrapped}"
            );
        }
    }
}

#[test]
fn pager_wrapper_leaves_a_here_document_delimiter_alone_on_its_line() {
    let command = "python3 - <<'PY'\nprint('ok')\nPY";
    for shell_type in ALL_SHELL_TYPES {
        let wrapped = wrap_command_without_pager(Some(shell_type), command);
        let lines: Vec<_> = wrapped.lines().collect();
        assert_eq!(lines[lines.len() - 2], "PY", "{shell_type:?}: {wrapped}");
        assert_eq!(
            lines[lines.len() - 1],
            closing_token(shell_type),
            "{shell_type:?}: {wrapped}"
        );
    }
}

#[test]
fn pager_wrapper_passes_a_command_through_for_an_unknown_shell() {
    let command = "echo start\necho done # trailing comment";
    assert_eq!(wrap_command_without_pager(None, command), command);
}

/// Locks in the contract that `ShellCommandExecutor`'s requested-command finish
/// detector reacts only to `BlockMetadataReceived` (precmd) and not to
/// `BlockWorkingDirectoryUpdated` (OSC 7). The detector relies on
/// `BlockMetadataReceived` firing exactly once per block; OSC 7 can fire many
/// times per block, so wiring it into the detector would resolve the wait
/// future before the requested command actually finishes.
#[test]
fn block_working_directory_updated_does_not_drain_finish_senders() {
    App::test((), |mut app| async move {
        let terminal_view_id = EntityId::new();
        let sessions = app.add_model(|_| Sessions::new_for_test());
        let (_model_events_tx, model_events_rx) = unbounded();
        let model_event_dispatcher =
            app.add_model(|ctx| ModelEventDispatcher::new(model_events_rx, sessions.clone(), ctx));
        let active_session = app.add_model(|ctx| {
            ActiveSession::new(sessions.clone(), model_event_dispatcher.clone(), ctx)
        });
        let terminal_model = Arc::new(FairMutex::new(TerminalModel::mock(None, None)));
        let executor = app.add_model(|ctx| {
            ShellCommandExecutor::new(
                active_session,
                terminal_model.clone(),
                &model_event_dispatcher,
                terminal_view_id,
                ctx,
            )
        });

        let block_id = BlockId::new();
        let selector = BlockSelector::Id(block_id);
        let (tx, _rx) = oneshot::channel::<()>();
        executor.update(&mut app, |executor, _ctx| {
            executor.block_finished_senders.insert(selector, tx);
        });
        assert_eq!(
            app.read(|ctx| executor.as_ref(ctx).block_finished_senders.len()),
            1
        );

        // OSC 7 update — must NOT drain or resolve the finish sender.
        model_event_dispatcher.update(&mut app, |_dispatcher, ctx| {
            ctx.emit(ModelEvent::BlockWorkingDirectoryUpdated(
                BlockWorkingDirectoryUpdatedEvent {
                    block_metadata: BlockMetadata::new(None, Some("/tmp/new".to_string())),
                    block_index: BlockIndex::zero(),
                    is_for_in_band_command: false,
                    is_done_bootstrapping: true,
                },
            ));
        });
        assert_eq!(
            app.read(|ctx| executor.as_ref(ctx).block_finished_senders.len()),
            1,
            "BlockWorkingDirectoryUpdated must not touch block_finished_senders — \
             that map is reserved for precmd (BlockMetadataReceived)"
        );

        // Precmd event — the senders map should be drained (and since the
        // block isn't in the terminal model, the sender is dropped).
        model_event_dispatcher.update(&mut app, |_dispatcher, ctx| {
            ctx.emit(ModelEvent::BlockMetadataReceived(
                BlockMetadataReceivedEvent {
                    block_metadata: BlockMetadata::new(None, Some("/tmp/precmd".to_string())),
                    block_index: BlockIndex::zero(),
                    is_after_in_band_command: false,
                    is_done_bootstrapping: true,
                },
            ));
        });
        assert_eq!(
            app.read(|ctx| executor.as_ref(ctx).block_finished_senders.len()),
            0,
            "BlockMetadataReceived should drain the finish senders"
        );
    });
}

fn shell_command_executor(
    app: &mut App,
) -> (
    ModelHandle<ShellCommandExecutor>,
    ModelHandle<ModelEventDispatcher>,
    Arc<FairMutex<TerminalModel>>,
) {
    let terminal_view_id = EntityId::new();
    let sessions = app.add_model(|_| Sessions::new_for_test());
    let (_model_events_tx, model_events_rx) = unbounded();
    let model_event_dispatcher =
        app.add_model(|ctx| ModelEventDispatcher::new(model_events_rx, sessions.clone(), ctx));
    let active_session =
        app.add_model(|ctx| ActiveSession::new(sessions, model_event_dispatcher.clone(), ctx));
    let terminal_model = Arc::new(FairMutex::new(TerminalModel::mock(None, None)));
    let executor = app.add_model(|ctx| {
        ShellCommandExecutor::new(
            active_session,
            terminal_model.clone(),
            &model_event_dispatcher,
            terminal_view_id,
            ctx,
        )
    });
    (executor, model_event_dispatcher, terminal_model)
}

fn read_shell_command_output(
    executor: &ModelHandle<ShellCommandExecutor>,
    block_id: &BlockId,
    app: &mut App,
) -> AIAgentActionResultType {
    let action = AIAgentAction {
        id: AIAgentActionId::from(format!("read-{block_id}")),
        task_id: TaskId::new("read-shell-output".to_owned()),
        action: AIAgentActionType::ReadShellCommandOutput {
            block_id: block_id.clone(),
            delay: Some(ShellCommandDelay::OnCompletion),
        },
        requires_result: true,
    };
    let execution: AnyActionExecution = executor.update(app, |executor, ctx| {
        executor
            .execute(
                ExecuteActionInput {
                    action: &action,
                    conversation_id: AIConversationId::new(),
                },
                ctx,
            )
            .into()
    });
    let AnyActionExecution::Sync(result) = execution else {
        panic!("expected a synchronous read of a finished block");
    };
    result
}

/// Has an agent run `ssh host` in the active block and the remote shell announce itself, returning
/// the `ssh` command's block.
fn start_agent_ssh_session(model: &mut TerminalModel, remote_session_id: u64) -> BlockId {
    model.simulate_block("ls", "");
    model
        .block_list_mut()
        .active_block_mut()
        .set_agent_interaction_mode_for_requested_command(
            "ssh".to_owned().into(),
            None,
            AIConversationId::new(),
        );
    model.simulate_long_running_block("ssh host", "Last login: today");
    let ssh_block_id = model.active_block_id().clone();
    model.ssh(SSHValue {
        remote_session_id: Some(remote_session_id),
        ..Default::default()
    });
    model.init_shell(InitShellValue {
        session_id: remote_session_id.into(),
        shell: "bash".into(),
        ..Default::default()
    });
    ssh_block_id
}

fn finished_output(result: AIAgentActionResultType) -> String {
    match result {
        AIAgentActionResultType::ReadShellCommandOutput(
            ReadShellCommandOutputResult::CommandFinished { output, .. },
        )
        | AIAgentActionResultType::TransferShellCommandControlToUser(
            TransferShellCommandControlToUserResult::CommandFinished { output, .. },
        ) => output,
        other => panic!("expected a finished command, got {other:?}"),
    }
}

#[test]
fn ssh_command_output_says_the_connection_is_established_until_the_session_ends() {
    App::test((), |mut app| async move {
        let (executor, _dispatcher, model) = shell_command_executor(&mut app);
        let ssh_block_id = start_agent_ssh_session(&mut model.lock(), 7);

        let connected = finished_output(read_shell_command_output(
            &executor,
            &ssh_block_id,
            &mut app,
        ));
        assert!(connected.ends_with(SSH_SESSION_ESTABLISHED_NOTE));
        assert!(!connected.contains(SSH_SESSION_ENDED_NOTE));

        model.lock().exit_shell(ExitShellValue {
            session_id: 7.into(),
        });

        let ended = finished_output(read_shell_command_output(
            &executor,
            &ssh_block_id,
            &mut app,
        ));
        assert!(ended.ends_with(SSH_SESSION_ENDED_NOTE));
        assert!(!ended.contains(SSH_SESSION_ESTABLISHED_NOTE));

        // The agent is told once that the session ended.
        let afterwards = finished_output(read_shell_command_output(
            &executor,
            &ssh_block_id,
            &mut app,
        ));
        assert_eq!(afterwards, "Last login: today");
    });
}

fn transfer_control_to_user(
    executor: &ModelHandle<ShellCommandExecutor>,
    app: &mut App,
) -> AnyActionExecution {
    let action = AIAgentAction {
        id: "transfer-control".to_owned().into(),
        task_id: TaskId::new("root".into()),
        requires_result: true,
        action: AIAgentActionType::TransferShellCommandControlToUser {
            reason: "Enter the sudo password".to_owned(),
        },
    };
    executor.update(app, |executor, ctx| {
        executor
            .execute(
                ExecuteActionInput {
                    action: &action,
                    conversation_id: AIConversationId::new(),
                },
                ctx,
            )
            .into()
    })
}

#[test]
fn control_transfer_hands_a_live_agent_ssh_session_to_the_user() {
    App::test((), |mut app| async move {
        let (executor, dispatcher, model) = shell_command_executor(&mut app);
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = events.clone();
        app.update(|ctx| {
            ctx.subscribe_to_model(&executor, move |_, event: &ShellCommandExecutorEvent, _| {
                observed.borrow_mut().push(event.clone());
            });
        });

        // With no running command and no SSH session there is nothing to hand over.
        model.lock().simulate_block("ls", "");
        assert!(matches!(
            transfer_control_to_user(&executor, &mut app),
            AnyActionExecution::Sync(AIAgentActionResultType::TransferShellCommandControlToUser(
                TransferShellCommandControlToUserResult::Error(ShellCommandError::BlockNotFound),
            ))
        ));
        assert!(events.borrow().is_empty());

        let ssh_block_id = start_agent_ssh_session(&mut model.lock(), 7);
        let AnyActionExecution::Async {
            execute_future,
            on_complete,
        } = transfer_control_to_user(&executor, &mut app)
        else {
            panic!("handing over a live SSH session must wait for the session to end");
        };
        assert!(matches!(
            events.borrow().as_slice(),
            [ShellCommandExecutorEvent::TransferSshSessionToUser]
        ));

        model.lock().exit_shell(ExitShellValue {
            session_id: 7.into(),
        });
        dispatcher.update(&mut app, |_, ctx| {
            ctx.emit(ModelEvent::ExitShell {
                session_id: 7.into(),
            });
        });
        let finished = execute_future.await;
        let result = app.update(|ctx| on_complete(finished, ctx));

        let AIAgentActionResultType::TransferShellCommandControlToUser(
            TransferShellCommandControlToUserResult::CommandFinished { block_id, .. },
        ) = &result
        else {
            panic!("the ended session must report the ssh command as finished, got {result:?}");
        };
        assert_eq!(block_id, &ssh_block_id);
        assert!(finished_output(result).ends_with(SSH_SESSION_ENDED_NOTE));
    });
}
