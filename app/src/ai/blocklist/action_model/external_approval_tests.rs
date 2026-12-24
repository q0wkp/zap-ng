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

/// The app with `frobnicate` on the ask list, and the events its action model emits.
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

fn id(id: &str) -> AIAgentActionId {
    AIAgentActionId::from(id.to_owned())
}

impl Asking {
    fn ask(&self, app: &mut App, action: &str, command: &str) -> ExternalCommandQuestion {
        let conversation_id = self.harness.conversation_id;
        self.model.update(app, |model, ctx| {
            model.ask_about_external_command(
                conversation_id,
                id(action),
                TaskId::new("task".to_owned()),
                command.to_owned(),
                EscapeChar::Backslash,
                ctx,
            )
        })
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

    fn verdict(&self, app: &App, command: &str) -> ExternalCommandVerdict {
        app.read(|ctx| {
            external_command_verdict(
                &self.harness.conversation_id,
                command,
                EscapeChar::Backslash,
                self.harness.terminal_view_id,
                ctx,
            )
        })
    }
}

#[test]
fn an_approved_command_is_left_to_the_agent_to_run() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut question = asking.ask(&mut app, "call", COMMAND);
        assert!(asking.is_blocked(&app, "call"));
        assert!(asking.conversation_is_blocked(&app));
        assert_eq!(question.answer.try_recv(), Ok(None));

        let conversation_id = asking.harness.conversation_id;
        asking.model.update(&mut app, |model, ctx| {
            // The card hands over the text it holds; the agent runs what it asked about.
            model.handle_requested_command_accepted(
                &id("call"),
                "frobnicate other".to_owned(),
                ctx,
            );
            model.execute_action(&id("call"), conversation_id, ctx);
        });

        assert_eq!(question.answer.try_recv(), Ok(Some(true)));
        assert!(!asking.has_status(&app, "call"), "nothing runs here");
        assert!(!asking.conversation_is_blocked(&app));
        assert_eq!(*asking.events.lock(), ["blocked", "running"]);
    });
}

#[test]
fn a_refused_command_leaves_the_turn_to_the_agent() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut question = asking.ask(&mut app, "call", COMMAND);

        let conversation_id = asking.harness.conversation_id;
        asking.model.update(&mut app, |model, ctx| {
            model.cancel_action_with_id(
                conversation_id,
                &id("call"),
                CancellationReason::ManuallyCancelled,
                ctx,
            );
        });

        assert_eq!(question.answer.try_recv(), Ok(Some(false)));
        assert!(!asking.has_status(&app, "call"));
        assert!(!asking.conversation_is_blocked(&app));
        assert_eq!(*asking.events.lock(), ["blocked", "withdrawn"]);
    });
}

#[test]
fn a_question_nobody_waits_on_goes_away() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let question = asking.ask(&mut app, "call", COMMAND);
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
        let mut question = asking.ask(&mut app, "call", COMMAND);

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
fn an_entry_remembered_for_the_pane_stops_the_questions() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        assert_eq!(asking.verdict(&app, COMMAND), ExternalCommandVerdict::Ask);

        let pane = asking.harness.terminal_view_id;
        BlocklistAIHistoryModel::handle(&app).update(&mut app, |history, _| {
            history.approval_memory_mut().remember(
                pane,
                [AgentModeCommandExecutionPredicate::new_regex("frobnicate .*").unwrap()],
            );
        });

        assert_eq!(
            asking.verdict(&app, COMMAND),
            ExternalCommandVerdict::Allowed
        );
        // A second request that was already waiting its turn is let through without a card.
        let mut question = asking.ask(&mut app, "call", COMMAND);
        assert_eq!(question.answer.try_recv(), Ok(Some(true)));
        assert_eq!(*asking.events.lock(), ["running"]);
    });
}

#[test]
fn the_deny_list_stands_above_an_approval() {
    App::test((), |mut app| async move {
        let asking = asking(&mut app);
        let mut question = asking.ask(&mut app, "call", COMMAND);
        app.update(|ctx| command_blacklist::add("frobnicate .*", ctx));
        assert_eq!(
            asking.verdict(&app, COMMAND),
            ExternalCommandVerdict::Denied
        );

        let conversation_id = asking.harness.conversation_id;
        asking.model.update(&mut app, |model, ctx| {
            model.execute_action(&id("call"), conversation_id, ctx);
        });

        assert_eq!(question.answer.try_recv(), Ok(Some(false)));
        assert!(!asking.has_status(&app, "call"));
    });
}
