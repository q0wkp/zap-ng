// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use ai_types::TaskId;
use warp_cli::agent::Harness;
use warp_util::path::EscapeChar;
use warpui::App;

use super::*;
use crate::ai::blocklist::hooks::test_utils::{action_model, hook_test_app};
use crate::ai::blocklist::{
    ExternalEffect, ExternalOptionKind, ExternalPermissionOption, ExternalQuestion,
};

fn request(title: &str, subject: ExternalSubject) -> ExternalPermissionRequest {
    let option = |id: &str, kind| ExternalPermissionOption {
        id: id.to_owned(),
        name: format!("Name of {id}"),
        kind,
    };
    ExternalPermissionRequest {
        agent: Harness::Claude,
        title: title.to_owned(),
        subject,
        note: String::new(),
        effect: ExternalEffect::Other,
        options: vec![
            option("first", ExternalOptionKind::AllowOnce),
            option("second", ExternalOptionKind::Unknown),
        ],
    }
}

#[test]
fn a_title_that_repeats_the_command_is_left_out() {
    let shows = |title| shows_title(&request(title, ExternalSubject::Command("rm a".to_owned())));
    assert!(!shows("`rm a`"));
    assert!(!shows("Run rm a"));
    assert!(!shows(" "));
    assert!(shows("Remove a file"));
    assert!(shows_title(&request(
        "Fetch",
        ExternalSubject::Input(String::new())
    )));
}

/// What the harness hears when `action` is taken on the card of a question.
fn answer_to(action: ExternalQuestionViewAction) -> ExternalAnswer {
    let (tx, rx) = std::sync::mpsc::channel();
    App::test((), move |mut app| async move {
        let harness = hook_test_app(&mut app);
        let model = action_model(&mut app, &harness);
        let conversation_id = harness.conversation_id;
        let id = AIAgentActionId::from("call".to_owned());
        let request = request("Fetch", ExternalSubject::Input(String::new()));
        let mut question: ExternalQuestion = model.update(&mut app, |model, ctx| {
            model.ask_external_permission(
                conversation_id,
                id.clone(),
                TaskId::new("task".to_owned()),
                request.clone(),
                EscapeChar::Backslash,
                ctx,
            )
        });
        let (_, view) = app.add_window(warpui::platform::WindowStyle::NotStealFocus, |ctx| {
            ExternalQuestionView::new(id, conversation_id, request, model, ctx)
        });
        view.update(&mut app, |view, ctx| view.handle_action(&action, ctx));
        tx.send(question.answer.try_recv().unwrap().unwrap())
            .unwrap();
    });
    rx.recv().unwrap()
}

#[test]
fn the_card_answers_with_the_option_chosen_on_it() {
    assert!(matches!(
        answer_to(ExternalQuestionViewAction::Choose(1)),
        ExternalAnswer::Chosen(option) if option.id == "second"
    ));
    assert_eq!(
        answer_to(ExternalQuestionViewAction::Reject),
        ExternalAnswer::Refused
    );
}
