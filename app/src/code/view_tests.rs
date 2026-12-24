// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::time::Duration;

use warp_editor::model::CoreEditorModel as _;
use warpui::App;
use warpui::r#async::Timer;
use warpui::platform::WindowStyle;
use zap_ng_ssh_manager::profiles::{MemoryOwner, Profile, append_note};

use super::*;
use crate::test_util::terminal::initialize_app_for_terminal_view;

const PROFILE: &str = "db";
const ALIAS: &str = "bastion";

/// The memory files of a stored profile and of a host of `~/.ssh/config`, neither there yet.
fn hosts_without_memory(app: &mut App) -> [PathBuf; 2] {
    initialize_app_for_terminal_view(app);
    app.add_singleton_model(FileModel::new);
    app.add_singleton_model(GlobalBufferModel::new);
    app.add_singleton_model(|_| CodeManager::default());
    app.add_singleton_model(|_| ToastStack);
    let profiles = app.add_singleton_model(|_| {
        SshProfiles::mock_with(vec![Profile {
            id: format!("openssh-config:{ALIAS}"),
            name: ALIAS.to_owned(),
            is_builtin: true,
            openssh_alias: Some(ALIAS.to_owned()),
            ..Default::default()
        }])
    });
    profiles.update(app, |profiles, ctx| {
        profiles.update(ctx, |document| {
            document.profiles.push(Profile {
                id: PROFILE.to_owned(),
                name: PROFILE.to_owned(),
                ..Default::default()
            });
        });
        [
            MemoryOwner::Profile(PROFILE.to_owned()),
            MemoryOwner::OpenSsh(ALIAS.to_owned()),
        ]
        .map(|owner| profiles.memory_path(&owner).unwrap())
    })
}

fn open(app: &mut App, path: &Path) -> ViewHandle<CodeView> {
    let source = CodeSource::Link {
        path: path.to_owned(),
        range_start: None,
        range_end: None,
    };
    app.add_window(WindowStyle::NotStealFocus, |ctx| {
        CodeView::new(source, None, ctx)
    })
    .1
}

async fn until(app: &mut App, what: &str, mut is_so: impl FnMut(&App) -> bool) {
    for _ in 0..500 {
        if is_so(app) {
            return;
        }
        Timer::after(Duration::from_millis(10)).await;
    }
    panic!("not {what}");
}

fn is_ready_for_first_note(app: &App, view: &ViewHandle<CodeView>) -> bool {
    view.read(app, |view, ctx| {
        view.tab_at(0).is_some_and(|tab| {
            let editor = tab.editor_view.as_ref(ctx);
            editor.is_new_file()
                && editor
                    .file_id()
                    .is_some_and(|id| GlobalBufferModel::as_ref(ctx).buffer_loaded(id))
        })
    })
}

fn type_text(app: &mut App, view: &ViewHandle<CodeView>, text: &str) {
    let editor = view.read(app, |view, ctx| {
        view.tab_at(0)
            .unwrap()
            .editor_view
            .as_ref(ctx)
            .editor()
            .clone()
    });
    editor.update(app, |editor, ctx| {
        editor
            .model
            .update(ctx, |model, ctx| model.user_insert(text, ctx));
    });
}

fn text(app: &App, view: &ViewHandle<CodeView>) -> String {
    view.read(app, |view, ctx| {
        let editor = view.tab_at(0).unwrap().editor_view.as_ref(ctx).editor();
        editor.as_ref(ctx).text(ctx).into_string()
    })
}

fn is_unsaved(app: &App, view: &ViewHandle<CodeView>) -> bool {
    view.read(app, |view, ctx| view.contains_unsaved_changes(ctx))
}

fn save(app: &mut App, view: &ViewHandle<CodeView>) {
    view.update(app, |view, ctx| {
        view.save_local(0, None, ctx);
    });
}

#[test]
fn a_memory_nothing_is_written_into_leaves_no_file() {
    App::test((), |mut app| async move {
        for path in hosts_without_memory(&mut app) {
            let directory_was_there = path.parent().unwrap().exists();
            let view = open(&mut app, &path);
            until(&mut app, "open", |app| is_ready_for_first_note(app, &view)).await;
            assert!(!is_unsaved(&app, &view));

            // A second tab of the same memory, saved empty like the first.
            let second = open(&mut app, &path);
            until(&mut app, "open", |app| {
                is_ready_for_first_note(app, &second)
            })
            .await;
            save(&mut app, &view);
            save(&mut app, &second);
            view.update(&mut app, |view, ctx| view.auto_save_all_unsaved_tabs(ctx));
            Timer::after(Duration::from_millis(100)).await;

            assert!(!path.exists());
            assert_eq!(path.parent().unwrap().exists(), directory_was_there);
        }
    });
}

#[test]
fn the_first_save_makes_the_memory() {
    App::test((), |mut app| async move {
        for path in hosts_without_memory(&mut app) {
            let view = open(&mut app, &path);
            until(&mut app, "open", |app| is_ready_for_first_note(app, &view)).await;
            type_text(&mut app, &view, "- the disk is small");
            assert!(is_unsaved(&app, &view));
            assert!(!path.exists());

            save(&mut app, &view);
            until(&mut app, "saved", |app| {
                view.read(app, |view, ctx| {
                    !view
                        .tab_at(0)
                        .unwrap()
                        .editor_view
                        .as_ref(ctx)
                        .is_new_file()
                })
            })
            .await;
            assert_eq!(
                std::fs::read_to_string(&path).unwrap().trim_end(),
                "- the disk is small"
            );
            assert!(!is_unsaved(&app, &view));
        }
    });
}

#[test]
fn a_first_note_of_the_agent_shows_in_the_open_editor() {
    App::test((), |mut app| async move {
        let [_, path] = hosts_without_memory(&mut app);
        let view = open(&mut app, &path);
        until(&mut app, "open", |app| is_ready_for_first_note(app, &view)).await;

        append_note(&path, "backups run at night", true).unwrap();
        SshProfiles::handle(&app).update(&mut app, |profiles, ctx| profiles.reload(ctx));
        until(&mut app, "shown", |app| {
            text(app, &view).trim_end() == "- backups run at night"
        })
        .await;
        assert!(!is_unsaved(&app, &view));
    });
}

#[test]
fn any_other_file_that_is_not_there_closes_its_tab() {
    App::test((), |mut app| async move {
        let [path, _] = hosts_without_memory(&mut app);
        let view = open(&mut app, &path.with_file_name("other.md"));
        until(&mut app, "closed", |app| {
            view.read(app, |view, _| view.tab_at(0).is_none())
        })
        .await;
    });
}
