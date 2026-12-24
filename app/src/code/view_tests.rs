use std::time::Duration;

use warp_editor::model::CoreEditorModel as _;
use warp_files::FileModel;
use warpui::App;
use warpui::r#async::Timer;
use warpui::platform::WindowStyle;
use zap_ng_ssh_manager::profiles::{MemoryOwner, Profile, append_note};

use super::*;
use crate::test_util::terminal::initialize_app_for_terminal_view;

fn initialize_app(app: &mut App) {
    initialize_app_for_terminal_view(app);
    app.add_singleton_model(FileModel::new);
    app.add_singleton_model(GlobalBufferModel::new);
    app.add_singleton_model(|_| CodeManager::default());
    app.add_singleton_model(|_| ToastStack);
}

fn open(app: &mut App, source: CodeSource) -> ViewHandle<CodeView> {
    app.add_window(WindowStyle::NotStealFocus, |ctx| {
        CodeView::new(source, None, ctx)
    })
    .1
}

fn project_rules(path: &Path) -> CodeSource {
    CodeSource::ProjectRules {
        location: LocalOrRemotePath::Local(path.to_owned()),
    }
}

fn link(path: &Path) -> CodeSource {
    CodeSource::Link {
        path: path.to_owned(),
        range_start: None,
        range_end: None,
    }
}

const PROFILE: &str = "db";
const ALIAS: &str = "bastion";

/// The memory files of a stored profile and of a host of `~/.ssh/config`, neither there yet.
fn hosts_without_memory(app: &mut App) -> [PathBuf; 2] {
    initialize_app(app);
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

async fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    for _ in 0..500 {
        if is_so() {
            return;
        }
        Timer::after(Duration::from_millis(10)).await;
    }
    panic!("not {what}");
}

fn read_editor<T>(
    app: &App,
    view: &ViewHandle<CodeView>,
    read: impl FnOnce(&LocalCodeEditorView, &AppContext) -> T,
) -> T {
    view.read(app, |view, ctx| {
        read(view.tab_at(0).unwrap().editor_view.as_ref(ctx), ctx)
    })
}

async fn until_new_file(app: &App, view: &ViewHandle<CodeView>) {
    until("open as a new file", || {
        read_editor(app, view, |editor, _| editor.is_new_file())
    })
    .await;
}

fn text(app: &App, view: &ViewHandle<CodeView>) -> String {
    read_editor(app, view, |editor, ctx| {
        editor.editor().as_ref(ctx).text(ctx).into_string()
    })
}

fn type_text(app: &mut App, view: &ViewHandle<CodeView>, text: &str) {
    let editor = read_editor(app, view, |editor, _| editor.editor().clone());
    editor.update(app, |editor, ctx| {
        editor
            .model
            .update(ctx, |model, ctx| model.user_insert(text, ctx));
    });
}

fn has_unsaved_changes(app: &App, view: &ViewHandle<CodeView>) -> bool {
    view.read(app, |view, ctx| view.contains_unsaved_changes(ctx))
}

fn save(app: &mut App, view: &ViewHandle<CodeView>) {
    view.update(app, |view, ctx| {
        view.handle_action(&CodeViewAction::SaveFile, ctx)
    });
}

/// Closes the first tab as its close button does. Returns whether the tab is gone.
fn close(app: &mut App, view: &ViewHandle<CodeView>) -> bool {
    view.update(app, |view, ctx| {
        view.handle_action(&CodeViewAction::RemoveTabAtIndex { index: 0 }, ctx);
        view.tab_count() == 0
    })
}

#[test]
fn text_in_a_missing_file_is_unsaved_until_the_first_save_creates_the_file() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().canonicalize().unwrap().join("project");

        for source in [
            project_rules(&project.join("WARP.md")),
            project_rules(&project.join("notes/removed.md")),
        ] {
            let path = source.path().unwrap();
            let view = open(&mut app, source);
            until_new_file(&app, &view).await;
            assert!(!has_unsaved_changes(&app, &view));

            type_text(&mut app, &view, "Use tabs");
            assert!(has_unsaved_changes(&app, &view), "{path:?}");
            assert!(!close(&mut app, &view));
            assert!(!path.exists());

            save(&mut app, &view);
            until("saved", || {
                read_editor(&app, &view, |editor, _| !editor.is_new_file())
            })
            .await;
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "Use tabs");
            assert!(!has_unsaved_changes(&app, &view));
            assert!(close(&mut app, &view));
        }
    });
}

#[test]
fn a_link_to_a_missing_file_leaves_no_tab() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let directory = tempfile::tempdir().unwrap();
        let view = open(&mut app, link(&directory.path().join("removed.md")));
        until("closed", || {
            view.read(&app, |view, _| view.tab_count() == 0)
        })
        .await;
    });
}

#[test]
fn text_in_an_untitled_file_is_unsaved() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let new_file = CodeSource::New {
            default_directory: None,
        };
        let empty = open(&mut app, new_file.clone());
        assert!(!has_unsaved_changes(&app, &empty));
        assert!(close(&mut app, &empty));

        let view = open(&mut app, new_file);
        type_text(&mut app, &view, "Use tabs");
        assert!(has_unsaved_changes(&app, &view));
        assert!(!close(&mut app, &view));
    });
}

#[test]
fn saving_a_missing_file_with_nothing_written_creates_nothing() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().canonicalize().unwrap().join("project");
        let path = project.join("WARP.md");

        let first = open(&mut app, project_rules(&path));
        until_new_file(&app, &first).await;
        let second = open(&mut app, project_rules(&path));
        until_new_file(&app, &second).await;

        save(&mut app, &first);
        save(&mut app, &second);
        type_text(&mut app, &first, "a");
        first.update(&mut app, |view, ctx| {
            let editor = view.tab_at(0).unwrap().editor_view.as_ref(ctx).editor();
            editor.clone().update(ctx, |editor, ctx| {
                editor.model.update(ctx, |model, ctx| model.backspace(ctx))
            });
        });
        save(&mut app, &first);
        first.update(&mut app, |view, ctx| view.auto_save_all_unsaved_tabs(ctx));
        Timer::after(Duration::from_millis(200)).await;

        assert!(!has_unsaved_changes(&app, &first));
        assert!(!project.exists());
    });
}

#[test]
fn a_missing_file_created_by_another_program_is_shown() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap().join("WARP.md");
        let view = open(&mut app, project_rules(&path));
        until_new_file(&app, &view).await;
        // The watcher starts on a thread of its own.
        Timer::after(Duration::from_millis(500)).await;

        std::fs::write(&path, "Use spaces").unwrap();
        until("shown", || text(&app, &view) == "Use spaces").await;

        assert!(!has_unsaved_changes(&app, &view));
        assert!(!read_editor(&app, &view, |editor, _| editor.is_new_file()));
    });
}

#[test]
fn text_in_a_missing_file_survives_another_program_creating_it() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap().join("WARP.md");
        let view = open(&mut app, project_rules(&path));
        until_new_file(&app, &view).await;
        Timer::after(Duration::from_millis(500)).await;

        type_text(&mut app, &view, "Use tabs");
        std::fs::write(&path, "Use spaces").unwrap();
        until("noticed", || {
            read_editor(&app, &view, |editor, _| !editor.is_new_file())
        })
        .await;

        assert_eq!(text(&app, &view), "Use tabs");
        assert!(has_unsaved_changes(&app, &view));
    });
}

#[test]
fn a_file_created_by_the_first_save_is_watched() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().canonicalize().unwrap().join("project");
        let path = project.join("WARP.md");
        let view = open(&mut app, project_rules(&path));
        until_new_file(&app, &view).await;

        type_text(&mut app, &view, "Use tabs");
        save(&mut app, &view);
        until("saved", || {
            !has_unsaved_changes(&app, &view) && path.exists()
        })
        .await;
        Timer::after(Duration::from_millis(500)).await;

        std::fs::write(&path, "Use spaces").unwrap();
        until("shown", || text(&app, &view) == "Use spaces").await;
        assert!(!has_unsaved_changes(&app, &view));
    });
}

#[test]
fn a_memory_nothing_is_written_into_leaves_no_file() {
    App::test((), |mut app| async move {
        for path in hosts_without_memory(&mut app) {
            let directory_was_there = path.parent().unwrap().exists();
            let view = open(&mut app, link(&path));
            until_new_file(&app, &view).await;
            // A second tab of the same memory, saved empty like the first.
            let second = open(&mut app, link(&path));
            until_new_file(&app, &second).await;
            save(&mut app, &view);
            save(&mut app, &second);
            view.update(&mut app, |view, ctx| view.auto_save_all_unsaved_tabs(ctx));
            Timer::after(Duration::from_millis(100)).await;

            assert!(!has_unsaved_changes(&app, &view));
            assert!(!path.exists());
            assert_eq!(path.parent().unwrap().exists(), directory_was_there);
        }
    });
}

#[test]
fn the_first_save_makes_the_memory() {
    App::test((), |mut app| async move {
        for path in hosts_without_memory(&mut app) {
            let view = open(&mut app, link(&path));
            until_new_file(&app, &view).await;
            type_text(&mut app, &view, "- the disk is small");
            assert!(has_unsaved_changes(&app, &view));
            assert!(!path.exists());

            save(&mut app, &view);
            until("saved", || {
                read_editor(&app, &view, |editor, _| !editor.is_new_file())
            })
            .await;
            assert_eq!(
                std::fs::read_to_string(&path).unwrap().trim_end(),
                "- the disk is small"
            );
            assert!(!has_unsaved_changes(&app, &view));
        }
    });
}

#[test]
fn a_first_note_of_the_agent_shows_in_the_open_editor() {
    App::test((), |mut app| async move {
        let [_, path] = hosts_without_memory(&mut app);
        let view = open(&mut app, link(&path));
        until_new_file(&app, &view).await;

        append_note(&path, "backups run at night", true).unwrap();
        SshProfiles::handle(&app).update(&mut app, |profiles, ctx| profiles.reload(ctx));
        until("shown", || {
            text(&app, &view).trim_end() == "- backups run at night"
        })
        .await;
        assert!(!has_unsaved_changes(&app, &view));
    });
}
