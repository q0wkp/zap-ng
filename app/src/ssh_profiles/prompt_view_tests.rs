// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use pathfinder_geometry::vector::vec2f;
use warp_core::ui::appearance::Appearance;
use warpui::platform::WindowStyle;
use warpui::{App, EntityIdSet, WindowId, WindowInvalidation};
use zap_ng_ssh_manager::SecretKind;
use zap_ng_ssh_manager::profiles::askpass::AskpassReply;

use super::*;
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::test_util::settings::initialize_settings_for_tests;

fn question(id: u64, prompt: SshPrompt) -> Question {
    Question {
        id,
        token: String::new(),
        profile_name: "web".into(),
        prompt,
        prefill: None,
        remember: None,
    }
}

fn host_key() -> SshPrompt {
    SshPrompt::HostKey {
        host: "web.lan".into(),
        key_type: "ED25519".into(),
        fingerprint: "SHA256:mVPwvezndPv/ARoIadVY98vAC0g+P/5633yTC4d/wXE".into(),
    }
}

fn password() -> SshPrompt {
    SshPrompt::Password {
        user: "root".into(),
        host: "web.lan".into(),
    }
}

fn other(text: &str) -> SshPrompt {
    SshPrompt::Other { text: text.into() }
}

fn username_request() -> UsernameRequest {
    UsernameRequest {
        profile: Profile {
            name: "web".into(),
            ..Default::default()
        },
        note_recent: true,
        profile_name: "web".into(),
        host: "web.lan".into(),
    }
}

/// Lays the window out and paints it once: a panic in the drawing code shows here.
fn build_scene(app: &mut App, window_id: WindowId) {
    let presenter = app.presenter(window_id).unwrap();
    let mut updated = EntityIdSet::default();
    updated.insert(app.root_view_id(window_id).unwrap());
    app.update(|ctx| {
        let mut presenter = presenter.borrow_mut();
        presenter.invalidate(
            WindowInvalidation {
                updated,
                ..Default::default()
            },
            ctx,
        );
        presenter.build_scene(vec2f(800., 600.), 1., None, ctx);
    });
}

fn open_prompt(app: &mut App) -> (WindowId, ViewHandle<SshPromptView>) {
    crate::i18n::init(Some("en"));
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| Appearance::mock());
    // The fields need it when they are made.
    app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
    app.add_singleton_model(SshAskpass::new);
    app.add_window(WindowStyle::NotStealFocus, SshPromptView::new)
}

/// Has ssh ask `question`, and returns where its answer arrives.
fn ask(app: &mut App, question: Question) -> Receiver<AskpassReply> {
    let askpass = app.read(|ctx| SshAskpass::handle(ctx));
    askpass.update(app, |askpass, ctx| askpass.ask_for_test(question, ctx))
}

fn shown_id(view: &SshPromptView) -> Option<u64> {
    match &view.shown {
        Some(Shown::Question(question)) => Some(question.id),
        _ => None,
    }
}

fn type_text(view: &mut SshPromptView, text: &str, ctx: &mut ViewContext<SshPromptView>) {
    let editor = view.editor().expect("a dialog with a field").clone();
    editor.update(ctx, |editor, ctx| editor.set_buffer_text(text, ctx));
}

/// Collects what the dialog reports.
fn events(app: &mut App, view: &ViewHandle<SshPromptView>) -> Arc<Mutex<Vec<SshPromptEvent>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    app.update(|ctx| {
        ctx.subscribe_to_view(view, move |_, event, _| {
            sink.lock().unwrap().push(event.clone());
        });
    });
    seen
}

#[test]
fn nothing_is_shown_until_ssh_asks() {
    App::test((), |mut app| async move {
        let (window_id, view) = open_prompt(&mut app);
        view.read(&app, |view, _| assert!(!view.is_showing()));
        build_scene(&mut app, window_id);
    });
}

#[test]
fn a_password_is_typed_into_a_masked_field_and_handed_to_ssh() {
    App::test((), |mut app| async move {
        let (window_id, view) = open_prompt(&mut app);
        let seen = events(&mut app, &view);
        let answer = ask(&mut app, question(1, password()));

        view.read(&app, |view, app| {
            let shown = view.shown.as_ref().expect("the question is shown");
            assert_eq!(shown.input(), PromptInput::Masked);
            assert_eq!(shown.title(), "Password");
            let placeholder = shown.placeholder();
            assert!(placeholder.starts_with("Password for "), "{placeholder}");
            assert!(placeholder.contains("root") && placeholder.contains("web.lan"));
            assert_eq!(shown.profile_name(), "web");
            // Nowhere to save the answer: no box. Nothing was rejected: no notice.
            assert_eq!(shown.remember_label(), None);
            assert_eq!(shown.rejected_notice(), None);
            assert!(view.editor().unwrap().as_ref(app).is_password());
            assert_eq!(view.typed_text(app), "");
        });
        build_scene(&mut app, window_id);

        view.update(&mut app, |view, ctx| {
            type_text(view, "secret", ctx);
            view.handle_action(&SshPromptAction::Submit, ctx);
            assert!(!view.is_showing());
        });
        assert_eq!(
            answer.try_recv().ok(),
            Some(AskpassReply::Answer("secret".into()))
        );
        let seen = seen.lock().unwrap();
        assert!(matches!(seen.first(), Some(SshPromptEvent::Changed)));
        assert!(matches!(seen.last(), Some(SshPromptEvent::Closed)));
    });
}

#[test]
fn a_rejected_saved_password_fills_the_field_and_is_said_so() {
    App::test((), |mut app| async move {
        let (window_id, view) = open_prompt(&mut app);
        let mut asked = question(1, password());
        asked.prefill = Some("old".into());
        asked.remember = Some(("id".into(), SecretKind::Password));
        let answer = ask(&mut app, asked);

        view.read(&app, |view, app| {
            let shown = view.shown.as_ref().unwrap();
            assert_eq!(view.typed_text(app), "old");
            assert_eq!(
                shown.rejected_notice().as_deref(),
                Some("The saved password was not accepted.")
            );
            assert_eq!(shown.remember_label().as_deref(), Some("Remember"));
            // The box starts unticked.
            assert!(!view.remember);
        });
        build_scene(&mut app, window_id);

        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::ToggleRemember, ctx);
            assert!(view.remember);
            view.handle_action(&SshPromptAction::ToggleRemember, ctx);
            assert!(!view.remember);
            // Escape in the field cancels.
            view.handle_action(&SshPromptAction::Cancel, ctx);
            assert!(!view.is_showing());
        });
        assert_eq!(answer.try_recv().ok(), Some(AskpassReply::Cancelled));
    });
}

#[test]
fn the_host_key_dialog_answers_with_its_buttons_and_keys() {
    App::test((), |mut app| async move {
        let (window_id, view) = open_prompt(&mut app);

        let answer = ask(&mut app, question(1, host_key()));
        view.read(&app, |view, _| {
            let shown = view.shown.as_ref().unwrap();
            assert_eq!(shown.title(), "Host key verification");
            assert_eq!(shown.input(), PromptInput::None);
            assert!(view.editor().is_none());
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::AcceptAndRemember, ctx);
        });
        assert_eq!(
            answer.try_recv().ok(),
            Some(AskpassReply::Answer("yes".into()))
        );

        // Enter presses the first button.
        let answer = ask(&mut app, question(2, host_key()));
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::KeyEnter, ctx);
        });
        assert_eq!(
            answer.try_recv().ok(),
            Some(AskpassReply::Answer("yes".into()))
        );

        // Escape disconnects, as the third button does.
        let answer = ask(&mut app, question(3, host_key()));
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::KeyEscape, ctx);
        });
        assert_eq!(answer.try_recv().ok(), Some(AskpassReply::Cancelled));
        let answer = ask(&mut app, question(4, host_key()));
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::Cancel, ctx);
            assert!(!view.is_showing());
        });
        assert_eq!(answer.try_recv().ok(), Some(AskpassReply::Cancelled));
    });
}

#[test]
fn a_confirmation_answers_yes_or_declines() {
    App::test((), |mut app| async move {
        let (window_id, view) = open_prompt(&mut app);
        let confirm = SshPrompt::Confirm {
            text: "Allow use of key id_ed25519?".into(),
        };
        let answer = ask(&mut app, question(1, confirm.clone()));
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            assert_eq!(view.shown.as_ref().unwrap().title(), "Confirmation");
            view.handle_action(&SshPromptAction::Yes, ctx);
        });
        assert_eq!(
            answer.try_recv().ok(),
            Some(AskpassReply::Answer("yes".into()))
        );
        let answer = ask(&mut app, question(2, confirm));
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::Cancel, ctx);
        });
        assert_eq!(answer.try_recv().ok(), Some(AskpassReply::Cancelled));
    });
}

#[test]
fn the_keys_of_a_dialog_with_a_field_are_left_to_the_field() {
    App::test((), |mut app| async move {
        let (_, view) = open_prompt(&mut app);
        let answer = ask(&mut app, question(1, password()));
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::KeyEnter, ctx);
            view.handle_action(&SshPromptAction::KeyEscape, ctx);
            assert_eq!(shown_id(view), Some(1));
        });
        assert!(answer.try_recv().is_err());
    });
}

#[test]
fn what_a_server_asks_is_shown_as_it_is() {
    App::test((), |mut app| async move {
        let (window_id, view) = open_prompt(&mut app);
        let mut code = question(
            1,
            other("Open https://login.example.com/device, then enter the code:"),
        );
        code.profile_name.clear();
        let answer = ask(&mut app, code);
        view.read(&app, |view, _| {
            let shown = view.shown.as_ref().unwrap();
            assert_eq!(shown.title(), "Keyboard-interactive auth");
            assert_eq!(shown.placeholder(), "Response");
            assert_eq!(shown.input(), PromptInput::Masked);
            assert_eq!(shown.links(), vec!["https://login.example.com/device"]);
            assert_eq!(view.mouse_states.links.len(), 1);
            assert_eq!(shown.profile_name(), "");
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            type_text(view, "123456", ctx);
            view.handle_action(&SshPromptAction::Submit, ctx);
        });
        assert_eq!(
            answer.try_recv().ok(),
            Some(AskpassReply::Answer("123456".into()))
        );

        // A question for who is logging in shows what is typed; one for a password
        // offers to save it.
        let _name = ask(&mut app, question(2, other("Username: ")));
        view.update(&mut app, |view, ctx| {
            assert_eq!(view.shown.as_ref().unwrap().input(), PromptInput::Plain);
            assert!(!view.editor().unwrap().as_ref(ctx).is_password());
            view.handle_action(&SshPromptAction::Cancel, ctx);
        });
        let mut asked = question(3, other("(root@web.lan) Password: "));
        asked.remember = Some(("id".into(), SecretKind::Password));
        let _password = ask(&mut app, asked);
        view.read(&app, |view, _| {
            assert_eq!(
                view.shown.as_ref().unwrap().remember_label().as_deref(),
                Some("Save password")
            );
        });
        build_scene(&mut app, window_id);
    });
}

#[test]
fn a_passphrase_dialog_names_the_key() {
    App::test((), |mut app| async move {
        let (window_id, view) = open_prompt(&mut app);
        let mut asked = question(
            1,
            SshPrompt::Passphrase {
                key: "/home/me/.ssh/id_ed25519".into(),
            },
        );
        asked.prefill = Some("old".into());
        let _answer = ask(&mut app, asked);
        view.read(&app, |view, _| {
            let shown = view.shown.as_ref().unwrap();
            assert_eq!(shown.title(), "Private key passphrase");
            assert_eq!(shown.input(), PromptInput::Masked);
            assert_eq!(
                shown.rejected_notice().as_deref(),
                Some("The saved passphrase was not accepted.")
            );
        });
        build_scene(&mut app, window_id);
    });
}

#[test]
fn what_is_typed_survives_a_question_arriving_behind_the_one_shown() {
    App::test((), |mut app| async move {
        let (_, view) = open_prompt(&mut app);
        let first = ask(&mut app, question(1, password()));
        view.update(&mut app, |view, ctx| type_text(view, "half-typed", ctx));

        let second = ask(&mut app, question(2, password()));
        view.read(&app, |view, app| {
            assert_eq!(shown_id(view), Some(1));
            assert_eq!(view.typed_text(app), "half-typed");
        });

        // Answering the first brings up the second, with an empty field.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::Submit, ctx);
            assert_eq!(shown_id(view), Some(2));
            assert_eq!(view.typed_text(ctx), "");
        });
        assert_eq!(
            first.try_recv().ok(),
            Some(AskpassReply::Answer("half-typed".into()))
        );
        assert!(second.try_recv().is_err());
    });
}

#[test]
fn a_question_answered_in_another_window_leaves_this_one() {
    App::test((), |mut app| async move {
        let (_, view) = open_prompt(&mut app);
        let (_, other_window) = app.add_window(WindowStyle::NotStealFocus, SshPromptView::new);
        let seen = events(&mut app, &view);
        let _first = ask(&mut app, question(1, host_key()));
        let _second = ask(&mut app, question(2, password()));
        view.read(&app, |view, _| assert_eq!(shown_id(view), Some(1)));
        other_window.read(&app, |view, _| assert_eq!(shown_id(view), Some(1)));

        other_window.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::AcceptAndRemember, ctx);
        });
        view.read(&app, |view, _| assert_eq!(shown_id(view), Some(2)));

        other_window.update(&mut app, |view, ctx| {
            view.handle_action(&SshPromptAction::Cancel, ctx);
        });
        view.read(&app, |view, _| assert!(!view.is_showing()));
        assert!(matches!(
            seen.lock().unwrap().last(),
            Some(SshPromptEvent::Closed)
        ));
    });
}

#[test]
fn a_profile_without_a_user_is_asked_for_one_first() {
    App::test((), |mut app| async move {
        let (window_id, view) = open_prompt(&mut app);
        let seen = events(&mut app, &view);
        view.update(&mut app, |view, ctx| {
            view.ask_username(username_request(), ctx);
            let shown = view.shown.as_ref().unwrap();
            assert_eq!(shown.title(), "Username");
            assert_eq!(shown.input(), PromptInput::Plain);
            let placeholder = shown.placeholder();
            assert!(placeholder.starts_with("Username for "), "{placeholder}");
            assert!(placeholder.contains("web.lan"));
            assert_eq!(shown.remember_label(), None);
        });
        build_scene(&mut app, window_id);

        // A question from ssh waits behind it.
        let _answer = ask(&mut app, question(1, password()));
        view.update(&mut app, |view, ctx| {
            assert!(matches!(view.shown, Some(Shown::Username(_))));
            type_text(view, " deploy ", ctx);
            view.handle_action(&SshPromptAction::Submit, ctx);
            assert_eq!(shown_id(view), Some(1));
        });
        {
            let seen = seen.lock().unwrap();
            let answered = seen.iter().find_map(|event| match event {
                SshPromptEvent::Username { request, user } => {
                    Some((request.note_recent, user.clone()))
                }
                _ => None,
            });
            assert_eq!(answered, Some((true, Some("deploy".to_string()))));
        }

        // Declined, or left empty: nobody to log in as.
        for action in [SshPromptAction::Cancel, SshPromptAction::Submit] {
            seen.lock().unwrap().clear();
            view.update(&mut app, |view, ctx| {
                // The password question is on: the request waits for it.
                view.ask_username(username_request(), ctx);
                assert_eq!(shown_id(view), Some(1));
                view.handle_action(&SshPromptAction::Cancel, ctx);
                assert!(matches!(view.shown, Some(Shown::Username(_))));
                view.handle_action(&action, ctx);
                assert!(!view.is_showing());
            });
            let declined = seen
                .lock()
                .unwrap()
                .iter()
                .any(|event| matches!(event, SshPromptEvent::Username { user: None, .. }));
            assert!(declined);
            let _answer = ask(&mut app, question(1, password()));
        }
    });
}
