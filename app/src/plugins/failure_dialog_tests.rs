// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::Cell;
use std::rc::Rc;

use warpui::App;
use warpui::platform::WindowStyle;

use super::*;
use crate::test_util::terminal::initialize_app_for_terminal_view;

const DETAILS: &str = "ZapNG: 1\nLog\n  one line\n";

/// Runs `test` with the dialog in a window, and with how often it said that it was closed.
fn with_dialog(
    test: impl FnOnce(&mut App, ViewHandle<PluginFailureDialog>, Rc<Cell<usize>>) + 'static,
) {
    App::test((), |mut app| async move {
        initialize_app_for_terminal_view(&mut app);
        let failure = Failure::of_test("probe", DETAILS);
        let (_, dialog) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            PluginFailureDialog::new(failure, ctx)
        });
        let closed = Rc::new(Cell::new(0));
        app.update(|ctx| {
            let closed = closed.clone();
            ctx.subscribe_to_view(&dialog, move |_, event, _| match event {
                PluginFailureDialogEvent::Closed => closed.set(closed.get() + 1),
            });
        });
        test(&mut app, dialog, closed);
    });
}

fn act(app: &mut App, dialog: &ViewHandle<PluginFailureDialog>, action: PluginFailureDialogAction) {
    dialog.update(app, |dialog, ctx| dialog.handle_action(&action, ctx));
}

#[test]
fn only_its_close_button_closes_it() {
    with_dialog(|app, dialog, closed| {
        act(app, &dialog, PluginFailureDialogAction::KeepOpen);
        assert_eq!(closed.get(), 0);
        act(app, &dialog, PluginFailureDialogAction::Close);
        assert_eq!(closed.get(), 1);
    });
}

#[test]
fn it_is_saved_as_often_as_the_user_likes_and_stays_open() {
    let directory = tempfile::tempdir().unwrap();
    let good = directory.path().join("details.txt");
    let bad = directory.path().join("no such folder/details.txt");
    with_dialog(move |app, dialog, closed| {
        let mut save = |path: &PathBuf| {
            dialog.update(app, |dialog, ctx| {
                dialog.save_to(path.clone(), ctx);
                dialog.saved.clone().unwrap()
            })
        };
        assert_eq!(save(&bad), Err(crate::t!("plugins-failure-save-no-folder")));
        assert_eq!(save(&good), Ok(good.clone()));
        assert_eq!(std::fs::read_to_string(&good).unwrap(), DETAILS);
        std::fs::remove_file(&good).unwrap();
        assert_eq!(save(&good), Ok(good.clone()));
        assert!(good.exists());
        assert_eq!(closed.get(), 0);
    });
}

#[test]
fn the_text_can_be_selected_and_not_changed() {
    with_dialog(|app, dialog, _| {
        let text = dialog.read(app, |dialog, _| dialog.text.clone());
        text.update(app, |text, ctx| {
            text.select_all(ctx);
            text.user_insert("gone", ctx);
            assert_eq!(text.selected_text(ctx), DETAILS);
            assert_eq!(text.buffer_text(ctx), DETAILS);
        });
    });
}

#[test]
fn a_program_that_asks_where_to_save_is_looked_up_on_the_path() {
    let directory = tempfile::tempdir().unwrap();
    let path = std::env::join_paths(["/nowhere", directory.path().to_str().unwrap()]).unwrap();
    assert!(!has_program(&path, &["zenity", "kdialog"]));
    std::fs::write(directory.path().join("kdialog"), "").unwrap();
    assert!(has_program(&path, &["zenity", "kdialog"]));
}
