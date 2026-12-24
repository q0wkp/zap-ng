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

/// Applies the deltas the way the diff view reads them: lines counted from 1, the end left out.
fn applied(old_text: &str, deltas: &[DiffDelta]) -> String {
    let lines: Vec<&str> = old_text.split_inclusive('\n').collect();
    let mut result = String::new();
    let mut next = 0;
    for delta in deltas {
        let range = &delta.replacement_line_range;
        result.push_str(&lines[next..range.start - 1].concat());
        result.push_str(&delta.insertion);
        next = range.end - 1;
    }
    result.push_str(&lines[next..].concat());
    result
}

#[test]
fn deltas_turn_the_old_text_into_the_new_one() {
    for (old, new) in [
        ("a\nb\nc\n", "a\nx\nc\n"),
        ("a\nb\nc\n", "a\nc\n"),
        ("a\nc\n", "a\nb\nc\n"),
        ("a\n", "z\na\nb\n"),
        ("a", "b"),
        ("a\n", ""),
        ("", "a\n"),
    ] {
        assert_eq!(applied(old, &line_deltas(old, new)), new, "{old:?}");
    }
    assert!(line_deltas("a\n", "a\n").is_empty());
}

#[test]
fn only_the_changed_places_of_a_long_text_are_shown() {
    let old: String = (1..=100).map(|line| format!("{line}\n")).collect();
    let new = old.replace("\n20\n", "\ntwenty\n").replace("\n80\n", "\n");
    assert_eq!(
        hunks(&old, &new),
        [
            (
                "17\n18\n19\n20\n21\n22\n23\n".to_owned(),
                "17\n18\n19\ntwenty\n21\n22\n23\n".to_owned()
            ),
            (
                "77\n78\n79\n80\n81\n82\n83\n".to_owned(),
                "77\n78\n79\n81\n82\n83\n".to_owned()
            ),
        ]
    );
}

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
