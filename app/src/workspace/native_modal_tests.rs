// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::RefCell;
use std::rc::Rc;

use warpui::modals::{AlertDialogWithCallbacks, AppModalCallback, ModalButton};
use warpui::platform::WindowStyle;
use warpui::{App, TypedActionView as _, ViewHandle};

use super::{NativeModal, NativeModalAction, dont_show_again_label};
use crate::test_util::settings::initialize_settings_for_tests;

/// A dialog with a button that confirms and one that cancels, each noting in `log` that it
/// ran, as the "Don't show again" callback does.
fn dialog(log: &Rc<RefCell<Vec<&'static str>>>) -> AlertDialogWithCallbacks<AppModalCallback> {
    let note = |what: &'static str| {
        let log = log.clone();
        move |_: &mut warpui::AppContext| log.borrow_mut().push(what)
    };
    AlertDialogWithCallbacks::for_app(
        "Title",
        "Body",
        vec![
            ModalButton::for_app("Confirm", note("confirm")),
            ModalButton::for_app("Cancel", note("cancel")),
        ],
        note("dont-show-again"),
    )
}

fn modal(app: &mut App) -> ViewHandle<NativeModal> {
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| warp_core::ui::appearance::Appearance::mock());
    let (_, modal) = app.add_window(WindowStyle::NotStealFocus, NativeModal::new);
    modal
}

#[test]
fn confirming_with_the_box_ticked_keeps_the_choice_before_the_button_runs() {
    App::test((), |mut app| async move {
        let modal = modal(&mut app);
        let log = Rc::new(RefCell::new(Vec::new()));
        modal.update(&mut app, |modal, ctx| {
            modal.set_alert_dialog(dialog(&log));
            modal.handle_action(&NativeModalAction::ToggleDontShowAgain, ctx);
            modal.handle_action(&NativeModalAction::Confirm, ctx);
        });
        assert_eq!(*log.borrow(), ["dont-show-again", "confirm"]);
    });
}

#[test]
fn cancelling_with_the_box_ticked_keeps_nothing() {
    App::test((), |mut app| async move {
        let modal = modal(&mut app);
        let log = Rc::new(RefCell::new(Vec::new()));
        modal.update(&mut app, |modal, ctx| {
            modal.set_alert_dialog(dialog(&log));
            modal.handle_action(&NativeModalAction::ToggleDontShowAgain, ctx);
            // Escape presses the last button.
            modal.handle_action(&NativeModalAction::Close, ctx);
        });
        assert_eq!(*log.borrow(), ["cancel"]);
    });
}

#[test]
fn a_dialog_without_the_box_keeps_nothing() {
    App::test((), |mut app| async move {
        let modal = modal(&mut app);
        let log = Rc::new(RefCell::new(Vec::new()));
        modal.update(&mut app, |modal, ctx| {
            modal.set_alert_dialog_without_dont_show_again(dialog(&log));
            assert!(!modal.offers_dont_show_again());
            // The box is not drawn, so nothing ticks it; a tick left over must not count.
            modal.handle_action(&NativeModalAction::ToggleDontShowAgain, ctx);
            modal.handle_action(&NativeModalAction::Confirm, ctx);
        });
        assert_eq!(*log.borrow(), ["confirm"]);

        // The next dialog offers the box again.
        modal.update(&mut app, |modal, _| {
            modal.set_alert_dialog(dialog(&log));
            assert!(modal.offers_dont_show_again());
        });
    });
}

#[test]
fn enter_cancels_a_dangerous_dialog_and_only_its_button_goes_on() {
    App::test((), |mut app| async move {
        let modal = modal(&mut app);
        let log = Rc::new(RefCell::new(Vec::new()));
        for (action, ran) in [
            (NativeModalAction::Confirm, "cancel"),
            (NativeModalAction::Close, "cancel"),
            (NativeModalAction::TriggerButtonCallback(0), "confirm"),
        ] {
            log.borrow_mut().clear();
            modal.update(&mut app, |modal, ctx| {
                modal.set_dangerous_alert_dialog(dialog(&log));
                assert!(!modal.offers_dont_show_again());
                assert_eq!(modal.highlighted_button(), 1);
                modal.handle_action(&action, ctx);
            });
            assert_eq!(*log.borrow(), [ran], "{action:?}");
        }
    });
}

#[test]
fn enter_goes_on_again_in_the_dialog_after_a_dangerous_one() {
    App::test((), |mut app| async move {
        let modal = modal(&mut app);
        let log = Rc::new(RefCell::new(Vec::new()));
        modal.update(&mut app, |modal, ctx| {
            modal.set_dangerous_alert_dialog(dialog(&log));
            modal.set_alert_dialog_without_dont_show_again(dialog(&log));
            assert_eq!(modal.highlighted_button(), 0);
            modal.handle_action(&NativeModalAction::Confirm, ctx);
        });
        assert_eq!(*log.borrow(), ["confirm"]);
    });
}

#[test]
fn the_box_shows_the_dialogs_own_label_or_the_shared_one() {
    App::test((), |mut app| async move {
        let modal = modal(&mut app);
        let log = Rc::new(RefCell::new(Vec::new()));
        let shown = |modal: &NativeModal| {
            dont_show_again_label(modal.alert_dialog.as_ref().expect("a dialog is set"))
        };
        modal.update(&mut app, |modal, _| {
            modal.set_alert_dialog(dialog(&log).with_dont_show_again_label("Don't ask again."));
            assert_eq!(shown(modal), "Don't ask again.");

            // The next dialog, which names no label, has the shared text again.
            modal.set_alert_dialog(dialog(&log));
            assert_eq!(shown(modal), "Don't show again.");
        });
    });
}
