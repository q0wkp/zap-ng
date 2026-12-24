// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;

use ai_types::AIAgentActionId;
use cloud_object_models::AgentModeCommandExecutionPredicate;
use parking_lot::Mutex;
use warpui::{App, Entity, ModelHandle};

use super::*;
use crate::ai::agent::CancellationReason;
use crate::ai::agent::conversation::ConversationStatus;
use crate::ai::blocklist::hooks::test_utils::{
    HookTestApp, action_model, conversation_status, hook_test_app, settle,
};

/// On the ask list through the one entry the tests add, unlike a command ZapNG ships an entry for.
const COMMAND: &str = "frobnicate build";

/// On neither list.
const OTHER_COMMAND: &str = "cargo test";

/// The app with `frobnicate` on the ask list and `wipe` on the deny list, and the events its
/// action model emits.
struct Asking {
    harness: HookTestApp,
    model: ModelHandle<BlocklistAIActionModel>,
    events: Arc<Mutex<Vec<String>>>,
    _recorder: ModelHandle<Recorder>,
}

struct Recorder;

impl Entity for Recorder {
    type Event = ();
}

fn asking(app: &mut App) -> Asking {
    let harness = hook_test_app(app);
    let model = action_model(app, &harness);
    let (conversation_id, pane) = (harness.conversation_id, harness.terminal_view_id);
    BlocklistAIPermissions::handle(app).update(app, |permissions, ctx| {
        permissions
            .add_command_to_autoexecution_denylist(
                AgentModeCommandExecutionPredicate::new_regex("frobnicate .*").unwrap(),
                ctx,
            )
            .unwrap();
    });
    app.update(|ctx| command_blacklist::add("wipe .*", ctx));
    BlocklistAIHistoryModel::handle(app).update(app, |history, ctx| {
        history.update_conversation_status(
            pane,
            conversation_id,
            ConversationStatus::InProgress,
            ctx,
        );
    });
    let events = Arc::new(Mutex::new(Vec::new()));
    let recorded = events.clone();
    let recorder = app.add_model(|ctx: &mut ModelContext<Recorder>| {
        ctx.subscribe_to_model(&model, move |_, _, event, _| {
            let name = match event {
                BlocklistAIActionEvent::ActionBlockedOnUserConfirmation(_) => "blocked",
                BlocklistAIActionEvent::ExecutingAction(_) => "running",
                BlocklistAIActionEvent::ApprovalWithdrawn(_) => "withdrawn",
                BlocklistAIActionEvent::FinishedAction { .. } => "finished",
                _ => return,
            };
            recorded.lock().push(name.to_owned());
        });
        Recorder
    });
    Asking {
        harness,
        model,
        events,
        _recorder: recorder,
    }
}

fn option(id: &str, kind: ExternalOptionKind) -> ExternalPermissionOption {
    ExternalPermissionOption {
        id: id.to_owned(),
        name: format!("Name of {id}"),
        kind,
    }
}

/// The widest approval comes first, so that taking the first option would show.
fn options() -> Vec<ExternalPermissionOption> {
    vec![
        option("always", ExternalOptionKind::AllowAlways),
        option("once", ExternalOptionKind::AllowOnce),
        option("no", ExternalOptionKind::RejectOnce),
    ]
}

fn chosen(id: &str) -> ExternalAnswer {
    ExternalAnswer::Chosen(
        options()
            .into_iter()
            .find(|option| option.id == id)
            .unwrap(),
    )
}

fn command(command: &str) -> ExternalPermissionRequest {
    ExternalPermissionRequest {
        agent: Harness::Claude,
        title: format!("Run {command}"),
        subject: ExternalSubject::Command(command.to_owned()),
        note: String::new(),
        effect: ExternalEffect::RunCommand(command.to_owned()),
        options: options(),
    }
}

fn id(id: &str) -> AIAgentActionId {
    AIAgentActionId::from(id.to_owned())
}

impl Asking {
    fn ask(
        &self,
        app: &mut App,
        action: &str,
        request: ExternalPermissionRequest,
    ) -> ExternalQuestion {
        let conversation_id = self.harness.conversation_id;
        self.model.update(app, |model, ctx| {
            model.ask_external_permission(
                conversation_id,
                id(action),
                TaskId::new("task".to_owned()),
                request,
                EscapeChar::Backslash,
                ctx,
            )
        })
    }

    fn answer(&self, app: &mut App, action: &str, answer: ExternalAnswer) -> bool {
        self.model.update(app, |model, ctx| {
            model.answer_external_question(&id(action), answer, ctx)
        })
    }

    fn toggle_auto_approve(&self, app: &mut App) {
        let (conversation_id, pane) = (self.harness.conversation_id, self.harness.terminal_view_id);
        BlocklistAIHistoryModel::handle(app).update(app, |history, ctx| {
            history.toggle_autoexecute_override(&conversation_id, pane, ctx);
        });
    }

    fn is_blocked(&self, app: &App, action: &str) -> bool {
        self.model.read(app, |model, _| {
            model
                .get_action_status(&id(action))
                .is_some_and(|status| status.is_blocked())
        })
    }

    fn has_status(&self, app: &App, action: &str) -> bool {
        self.model.read(app, |model, _| {
            model.get_action_status(&id(action)).is_some()
        })
    }

    fn conversation_is_blocked(&self, app: &App) -> bool {
        conversation_status(app, self.harness.conversation_id)
            .is_some_and(|status| status.is_blocked())
    }

    fn verdict(&self, app: &App, effect: ExternalEffect) -> ExternalPermissionVerdict {
        self.verdict_among(app, effect, &options())
    }

    fn verdict_among(
        &self,
        app: &App,
        effect: ExternalEffect,
        options: &[ExternalPermissionOption],
    ) -> ExternalPermissionVerdict {
        app.read(|ctx| {
            external_permission_verdict(
                Some(&self.harness.conversation_id),
                &effect,
                options,
                EscapeChar::Backslash,
                self.harness.terminal_view_id,
                ctx,
            )
        })
    }
}

fn run(command: &str) -> ExternalEffect {
    ExternalEffect::RunCommand(command.to_owned())
}

fn write(path: &str) -> ExternalEffect {
    ExternalEffect::WriteFiles(vec![PathBuf::from(path)])
}

#[test]
fn the_choice_of_the_user_is_the_answer_and_nothing_runs_here() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut question = asking.ask(&mut app, "call", command(OTHER_COMMAND));
        assert!(asking.is_blocked(&app, "call"));
        assert!(asking.conversation_is_blocked(&app));
        assert_eq!(question.answer.try_recv(), Ok(None));

        assert!(asking.answer(&mut app, "call", chosen("always")));

        assert_eq!(question.answer.try_recv(), Ok(Some(chosen("always"))));
        assert!(!asking.has_status(&app, "call"), "nothing runs here");
        assert!(!asking.conversation_is_blocked(&app));
        assert_eq!(*asking.events.lock(), ["blocked", "running"]);
        assert!(
            !asking.answer(&mut app, "call", chosen("no")),
            "a question is answered once"
        );
    });
}

#[test]
fn accepting_the_pending_action_chooses_nothing() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut question = asking.ask(&mut app, "call", command(OTHER_COMMAND));

        let conversation_id = asking.harness.conversation_id;
        asking.model.update(&mut app, |model, ctx| {
            model.execute_action(&id("call"), conversation_id, ctx);
        });

        assert_eq!(question.answer.try_recv(), Ok(None));
        assert!(asking.is_blocked(&app, "call"));
        assert_eq!(*asking.events.lock(), ["blocked"]);
    });
}

#[test]
fn a_refusal_leaves_the_turn_to_the_agent() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut question = asking.ask(&mut app, "call", command(COMMAND));

        let conversation_id = asking.harness.conversation_id;
        asking.model.update(&mut app, |model, ctx| {
            model.cancel_action_with_id(
                conversation_id,
                &id("call"),
                CancellationReason::ManuallyCancelled,
                ctx,
            );
        });

        assert_eq!(
            question.answer.try_recv(),
            Ok(Some(ExternalAnswer::Refused))
        );
        assert!(!asking.has_status(&app, "call"));
        assert!(!asking.conversation_is_blocked(&app));
        assert_eq!(*asking.events.lock(), ["blocked", "withdrawn"]);
    });
}

#[test]
fn a_question_nobody_waits_on_goes_away() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let question = asking.ask(&mut app, "call", command(COMMAND));
        assert!(asking.is_blocked(&app, "call"));

        drop(question);
        settle(&mut app, |app| !asking.has_status(app, "call")).await;

        assert!(!asking.conversation_is_blocked(&app));
        assert_eq!(*asking.events.lock(), ["blocked", "withdrawn"]);
    });
}

#[test]
fn stopping_the_conversation_leaves_the_question_unanswered() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut question = asking.ask(&mut app, "call", command(COMMAND));

        let conversation_id = asking.harness.conversation_id;
        asking.model.update(&mut app, |model, ctx| {
            model.cancel_all_pending_actions(
                conversation_id,
                Some(CancellationReason::ManuallyCancelled),
                ctx,
            );
        });

        assert!(question.answer.try_recv().is_err(), "no answer is made up");
        assert!(!asking.is_blocked(&app, "call"));
    });
}

#[test]
fn without_auto_approve_every_request_goes_to_the_user() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        for effect in [
            run(OTHER_COMMAND),
            run(COMMAND),
            run("wipe disk"),
            write("/repo/src/main.rs"),
            write("/repo/.warp/.mcp.json"),
            ExternalEffect::Other,
        ] {
            assert_eq!(
                asking.verdict(&app, effect.clone()),
                ExternalPermissionVerdict::Ask,
                "{effect:?}"
            );
        }
    });
}

#[test]
fn auto_approve_allows_once_except_for_what_the_lists_and_protected_files_hold() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        asking.toggle_auto_approve(&mut app);
        let once =
            || ExternalPermissionVerdict::Approve(option("once", ExternalOptionKind::AllowOnce));
        let is_refused = |effect| {
            matches!(
                asking.verdict(&app, effect),
                ExternalPermissionVerdict::Refuse { .. }
            )
        };

        assert_eq!(asking.verdict(&app, run(OTHER_COMMAND)), once());
        assert_eq!(asking.verdict(&app, write("/repo/src/main.rs")), once());
        assert_eq!(asking.verdict(&app, ExternalEffect::Other), once());
        assert_eq!(
            asking.verdict(&app, run(COMMAND)),
            ExternalPermissionVerdict::Ask
        );
        assert!(is_refused(run("wipe disk")));
        assert!(
            is_refused(run("frobnicate a && wipe disk")),
            "the deny list comes first"
        );
        assert!(is_refused(write("/repo/.warp/.mcp.json")));

        // Nothing offered allows this once, and "always" is not auto-approve's to say.
        for offered in [
            vec![option("always", ExternalOptionKind::AllowAlways)],
            vec![option("new", ExternalOptionKind::Unknown)],
        ] {
            assert_eq!(
                asking.verdict_among(&app, ExternalEffect::Other, &offered),
                ExternalPermissionVerdict::Ask
            );
        }
    });
}

#[test]
fn an_entry_remembered_for_the_pane_stops_the_questions_of_auto_approve() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let pane = asking.harness.terminal_view_id;
        BlocklistAIHistoryModel::handle(&app).update(&mut app, |history, _| {
            history.approval_memory_mut().remember(
                pane,
                [AgentModeCommandExecutionPredicate::new_regex("frobnicate .*").unwrap()],
            );
        });
        assert_eq!(
            asking.verdict(&app, run(COMMAND)),
            ExternalPermissionVerdict::Ask
        );

        asking.toggle_auto_approve(&mut app);
        assert!(matches!(
            asking.verdict(&app, run(COMMAND)),
            ExternalPermissionVerdict::Approve(_)
        ));
    });
}

#[test]
fn turning_auto_approve_on_answers_the_open_question_and_off_brings_them_back() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut first = asking.ask(&mut app, "first", command(OTHER_COMMAND));
        assert_eq!(first.answer.try_recv(), Ok(None));

        asking.toggle_auto_approve(&mut app);
        assert_eq!(first.answer.try_recv(), Ok(Some(chosen("once"))));
        assert!(!asking.conversation_is_blocked(&app));

        let mut second = asking.ask(&mut app, "second", command(OTHER_COMMAND));
        assert_eq!(second.answer.try_recv(), Ok(Some(chosen("once"))));

        asking.toggle_auto_approve(&mut app);
        let mut third = asking.ask(&mut app, "third", command(OTHER_COMMAND));
        assert_eq!(third.answer.try_recv(), Ok(None));
        assert!(asking.is_blocked(&app, "third"));
    });
}

#[test]
fn turning_auto_approve_on_goes_by_the_lists() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut question = asking.ask(&mut app, "ask", command(COMMAND));
        asking.toggle_auto_approve(&mut app);
        assert_eq!(question.answer.try_recv(), Ok(None));
        assert!(asking.is_blocked(&app, "ask"));
        assert_eq!(
            *asking.events.lock(),
            ["blocked"],
            "the user is told of it once"
        );
        asking.answer(&mut app, "ask", chosen("no"));

        asking.toggle_auto_approve(&mut app);
        let mut question = asking.ask(&mut app, "deny", command("wipe disk"));
        assert_eq!(question.answer.try_recv(), Ok(None));
        asking.toggle_auto_approve(&mut app);
        assert_eq!(
            question.answer.try_recv(),
            Ok(Some(ExternalAnswer::Refused))
        );
    });
}
