// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use pathfinder_geometry::vector::vec2f;
use warpui::platform::WindowStyle;
use warpui::{App, EntityIdSet, WindowId, WindowInvalidation};
use zap_ng_ssh_manager::profiles::ProfilesDocument;

use super::*;
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::test_util::settings::initialize_settings_for_tests;

fn profile(id: &str, name: &str, group: &str, host: &str) -> Profile {
    let mut profile = Profile {
        id: id.into(),
        name: name.into(),
        group: group.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    profile
}

/// Ungrouped: solo. Work: web and api. Imported from .ssh/config: box.
fn document() -> ProfilesDocument {
    let mut document = ProfilesDocument::default();
    document.groups.push(ProfileGroup {
        id: "w".into(),
        name: "Work".into(),
        ..Default::default()
    });
    document.profiles = vec![
        profile("p-web", "web", "w", "web.lan"),
        profile("p-api", "api", "w", "api.lan"),
        profile("p-solo", "solo", "", "solo.example"),
    ];
    document
}

fn builtins() -> Vec<Profile> {
    let mut imported = profile("openssh-config:box", "box", IMPORTED_GROUP_NAME, "box");
    imported.is_builtin = true;
    imported.openssh_alias = Some("box".into());
    vec![template_profile(), imported]
}

/// Lays the window out and paints it once, so that a panic in the rendering code shows.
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
        presenter.build_scene(vec2f(320., 480.), 1., None, ctx);
    });
}

/// A window holding the tree over `document`, whose files are in `directory`.
fn open_tree(
    app: &mut App,
    directory: &tempfile::TempDir,
    document: ProfilesDocument,
) -> (WindowId, ViewHandle<SshProfileTree>) {
    crate::i18n::init(Some("en"));
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| Appearance::mock());
    // The editors read it when they are made.
    app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
    let path = directory.path().to_path_buf();
    app.add_singleton_model(move |_| SshProfiles::for_test_with(&path, document, builtins()));
    app.add_singleton_model(crate::ssh_profiles::ZmxSessions::new);
    app.add_window(WindowStyle::NotStealFocus, SshProfileTree::new)
}

/// Each row as its depth and its group or profile id.
fn outline(view: &SshProfileTree) -> Vec<String> {
    view.rows
        .iter()
        .map(|row| match row {
            TreeRow::Group(group) => format!("{}:[{}]", group.depth, group.id),
            TreeRow::Profile(row) => format!("{}:{}", row.depth, row.profile.id),
        })
        .collect()
}

fn labels(items: &[MenuItem<SshProfileTreeAction>]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            MenuItem::Item(fields) => Some(fields.label().to_string()),
            _ => None,
        })
        .collect()
}

fn launched(view: &SshProfileTree) -> Vec<(String, bool)> {
    view.dispatched
        .iter()
        .filter_map(|action| match action {
            WorkspaceAction::LaunchSshProfile {
                profile,
                note_recent,
            } => Some((profile.id.clone(), *note_recent)),
            _ => None,
        })
        .collect()
}

const ALL_ROWS: [&str; 7] = [
    "0:[ungrouped]",
    "1:p-solo",
    "0:[w]",
    "1:p-api",
    "1:p-web",
    "0:[imported-from-ssh-config]",
    "1:openssh-config:box",
];

#[test]
fn the_tree_lists_filters_folds_selects_and_launches() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, view) = open_tree(&mut app, &directory, document());
        view.read(&app, |view, _| {
            assert_eq!(outline(view), ALL_ROWS);
            assert!(!view.is_empty);
        });
        build_scene(&mut app, window_id);

        // Typing into the filter keeps the matches and their groups.
        view.update(&mut app, |view, ctx| {
            view.filter_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text("API", ctx));
        });
        view.read(&app, |view, _| {
            assert_eq!(outline(view), ["0:[w]", "1:p-api"]);
        });
        build_scene(&mut app, window_id);

        // A click on a group while filtering folds nothing.
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::ClickRow(TreeRowId::Group("w".into())),
                ctx,
            );
        });
        view.read(&app, |view, app| {
            assert_eq!(outline(view), ["0:[w]", "1:p-api"]);
            assert!(!SshProfiles::as_ref(app).state().is_collapsed("w"));
        });

        view.update(&mut app, |view, ctx| {
            view.filter_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text("", ctx));
        });
        view.read(&app, |view, _| assert_eq!(outline(view), ALL_ROWS));

        // A click on a group folds it, and the fold is remembered.
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::ClickRow(TreeRowId::Group("w".into())),
                ctx,
            );
        });
        view.read(&app, |view, app| {
            assert_eq!(
                outline(view),
                [
                    "0:[ungrouped]",
                    "1:p-solo",
                    "0:[w]",
                    "0:[imported-from-ssh-config]",
                    "1:openssh-config:box",
                ]
            );
            assert_eq!(view.selected, Some(TreeRowId::Group("w".into())));
            assert!(SshProfiles::as_ref(app).state().is_collapsed("w"));
        });
        build_scene(&mut app, window_id);

        // Right unfolds the selected group, Down moves into it, Left goes back to it.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::Unfold, ctx);
        });
        view.update(&mut app, |view, ctx| {
            assert_eq!(outline(view), ALL_ROWS);
            view.handle_action(&SshProfileTreeAction::MoveSelection(1), ctx);
            assert_eq!(view.selected, Some(TreeRowId::Profile("p-api".into())));
            view.handle_action(&SshProfileTreeAction::Fold, ctx);
            assert_eq!(view.selected, Some(TreeRowId::Group("w".into())));
            view.handle_action(&SshProfileTreeAction::MoveSelection(2), ctx);
            assert_eq!(view.selected, Some(TreeRowId::Profile("p-web".into())));
        });

        // A click only selects; Enter and a double click connect, noting the profile as
        // recently used.
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::ClickRow(TreeRowId::Profile("p-solo".into())),
                ctx,
            );
            assert!(launched(view).is_empty());
            view.handle_action(&SshProfileTreeAction::LaunchSelected, ctx);
            view.handle_action(
                &SshProfileTreeAction::Launch("openssh-config:box".into()),
                ctx,
            );
            assert_eq!(
                launched(view),
                [
                    ("p-solo".to_string(), true),
                    ("openssh-config:box".to_string(), true)
                ]
            );
        });
        // The menu's "Run in split pane" asks the workspace for a split, not for a tab.
        view.update(&mut app, |view, ctx| {
            let tabs = launched(view).len();
            view.handle_action(
                &SshProfileTreeAction::LaunchInSplitPane("p-web".into()),
                ctx,
            );
            assert_eq!(launched(view).len(), tabs);
            assert!(matches!(
                view.dispatched.last(),
                Some(WorkspaceAction::LaunchSshProfileInSplitPane { profile, note_recent: true })
                    if profile.id == "p-web"
            ));
        });
        build_scene(&mut app, window_id);
    });
}

#[test]
fn the_menus_offer_what_each_row_allows() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, view) = open_tree(&mut app, &directory, document());
        view.read(&app, |view, app| {
            let profiles = SshProfiles::as_ref(app);
            let menu = |id: Option<TreeRowId>| view.menu_items(id.as_ref(), profiles);

            let stored = menu(Some(TreeRowId::Profile("p-web".into())));
            assert_eq!(
                labels(&stored),
                [
                    "Run",
                    "Run in split pane",
                    "SFTP",
                    "Edit profile",
                    "Duplicate",
                    "Edit memory",
                    "Hide",
                    "Delete"
                ]
            );
            let MenuItem::Item(memory) = &stored[5] else {
                panic!("expected an item");
            };
            assert!(!memory.is_disabled());
            assert!(matches!(
                memory.on_select_action(),
                Some(SshProfileTreeAction::EditMemory(profile)) if profile == "p-web"
            ));
            // A stored profile can be moved: out of its group, or into another; the group it
            // is in is listed and cannot be chosen.
            let Some(MenuItem::Submenu {
                fields,
                menu: targets,
            }) = stored
                .iter()
                .find(|item| matches!(item, MenuItem::Submenu { .. }))
            else {
                panic!("expected the groups to move to");
            };
            assert_eq!(fields.label(), "Move to group");
            assert_eq!(labels(&targets.items()), ["Ungrouped", "Work"]);
            let items = targets.items();
            let [MenuItem::Item(ungrouped), MenuItem::Item(work)] = items.as_slice() else {
                panic!("expected two groups");
            };
            assert!(!ungrouped.is_disabled());
            assert!(work.is_disabled());
            assert!(matches!(
                ungrouped.on_select_action(),
                Some(SshProfileTreeAction::MoveProfile { profile, group })
                    if profile == "p-web" && group.is_empty()
            ));
            // A built-in profile is neither edited in place nor deleted, and stays where it is.
            let built_in = menu(Some(TreeRowId::Profile("openssh-config:box".into())));
            assert_eq!(
                labels(&built_in),
                [
                    "Run",
                    "Run in split pane",
                    "SFTP",
                    "Edit profile",
                    "Duplicate",
                    "Edit memory",
                    "Hide"
                ]
            );
            let MenuItem::Item(split) = &built_in[1] else {
                panic!("expected an item");
            };
            assert!(matches!(
                split.on_select_action(),
                Some(SshProfileTreeAction::LaunchInSplitPane(id)) if id == "openssh-config:box"
            ));
            let MenuItem::Item(edit) = &built_in[3] else {
                panic!("expected an item");
            };
            assert!(edit.is_disabled());
            // A host of ~/.ssh/config has a memory of its own, under its alias.
            let MenuItem::Item(memory) = &built_in[5] else {
                panic!("expected an item");
            };
            assert!(!memory.is_disabled());
            assert!(
                !built_in
                    .iter()
                    .any(|item| matches!(item, MenuItem::Submenu { .. }))
            );

            assert_eq!(
                labels(&menu(Some(TreeRowId::Group("w".into())))),
                [
                    "Collapse group",
                    "Open all in group",
                    "New profile in this group",
                    "Edit group",
                    "Delete group"
                ]
            );
            assert_eq!(
                labels(&menu(Some(TreeRowId::Group(
                    "imported-from-ssh-config".into()
                )))),
                ["Collapse group", "Open all in group", "Edit group"]
            );
            assert_eq!(
                labels(&menu(None)),
                ["New profile", "New profile group", "Manage profiles"]
            );
        });

        // Choosing a group in that menu moves the profile there.
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::MoveProfile {
                    profile: "p-web".into(),
                    group: String::new(),
                },
                ctx,
            );
        });
        app.read(|app| {
            let document = SshProfiles::as_ref(app).document();
            assert_eq!(document.profile("p-web").unwrap().group, "");
        });

        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::OpenMenu {
                    target: Some(TreeRowId::Profile("p-web".into())),
                    position: vec2f(20., 60.),
                },
                ctx,
            );
            assert_eq!(view.menu_target, Some(TreeRowId::Profile("p-web".into())));
        });
        build_scene(&mut app, window_id);
    });
}

#[test]
fn profiles_are_edited_copied_hidden_and_moved() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (_, view) = open_tree(&mut app, &directory, document());
        let edited = |view: &SshProfileTree| -> Vec<SshEditTarget> {
            view.dispatched
                .iter()
                .filter_map(|action| match action {
                    WorkspaceAction::EditSshProfile(target) => Some((**target).clone()),
                    _ => None,
                })
                .collect()
        };

        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::EditProfile("p-web".into()), ctx);
            // A built-in profile is not opened in the editor as it is.
            view.handle_action(
                &SshProfileTreeAction::EditProfile("openssh-config:box".into()),
                ctx,
            );
            view.handle_action(
                &SshProfileTreeAction::DuplicateProfile("openssh-config:box".into()),
                ctx,
            );
            view.handle_action(&SshProfileTreeAction::DuplicateProfile("p-web".into()), ctx);
            view.handle_action(&SshProfileTreeAction::NewProfileInGroup("w".into()), ctx);
            view.handle_action(&SshProfileTreeAction::EditGroup("w".into()), ctx);
            view.handle_action(&SshProfileTreeAction::OpenSelector, ctx);
            view.handle_action(&SshProfileTreeAction::ManageProfiles, ctx);

            let targets = edited(view);
            assert_eq!(targets.len(), 5);
            let SshEditTarget::Profile(stored) = &targets[0] else {
                panic!("expected a profile");
            };
            assert_eq!(stored.id, "p-web");
            // The copy of an imported host keeps its name, belongs to no group and is the
            // user's own.
            let SshEditTarget::Profile(copy) = &targets[1] else {
                panic!("expected a profile");
            };
            assert_eq!(
                (copy.id.as_str(), copy.name.as_str(), copy.group.as_str()),
                ("", "box", "")
            );
            assert!(!copy.is_builtin);
            let SshEditTarget::Profile(copy) = &targets[2] else {
                panic!("expected a profile");
            };
            assert_eq!(
                (copy.id.as_str(), copy.name.as_str(), copy.group.as_str()),
                ("", "web copy", "w")
            );
            let SshEditTarget::Profile(new) = &targets[3] else {
                panic!("expected a profile");
            };
            assert_eq!(
                (new.id.as_str(), new.name.as_str(), new.group.as_str()),
                ("", "", "w")
            );
            assert!(matches!(&targets[4], SshEditTarget::Group(group) if group.id == "w"));
            assert!(matches!(
                view.dispatched[view.dispatched.len() - 2],
                WorkspaceAction::OpenSshProfileSelector
            ));
            assert!(matches!(
                view.dispatched[view.dispatched.len() - 1],
                WorkspaceAction::OpenSshProfilesSettings
            ));
        });

        // A hidden profile leaves the tree; a profile dropped on a group moves there.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::HideProfile("p-api".into()), ctx);
            view.handle_action(
                &SshProfileTreeAction::MoveProfile {
                    profile: "p-solo".into(),
                    group: "w".into(),
                },
                ctx,
            );
            view.handle_action(
                &SshProfileTreeAction::MoveProfile {
                    profile: "p-web".into(),
                    group: String::new(),
                },
                ctx,
            );
            // Neither a built-in profile nor a made-up group takes part.
            view.handle_action(
                &SshProfileTreeAction::MoveProfile {
                    profile: "openssh-config:box".into(),
                    group: "w".into(),
                },
                ctx,
            );
            view.handle_action(
                &SshProfileTreeAction::MoveProfile {
                    profile: "p-solo".into(),
                    group: "imported-from-ssh-config".into(),
                },
                ctx,
            );
        });
        view.read(&app, |view, _| {
            assert_eq!(
                outline(view),
                [
                    "0:[ungrouped]",
                    "1:p-web",
                    "0:[w]",
                    "1:p-solo",
                    "0:[imported-from-ssh-config]",
                    "1:openssh-config:box",
                ]
            );
        });
    });
}

#[test]
fn a_new_group_is_named_in_the_tree_and_groups_ask_before_they_go() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, view) = open_tree(&mut app, &directory, document());

        // The row for the name stays through an empty Enter, and Escape drops it.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::NewGroup, ctx);
            assert!(view.is_naming_new_group);
            view.handle_new_group_editor_event(&EditorEvent::Enter, ctx);
            assert!(view.is_naming_new_group);
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_new_group_editor_event(&EditorEvent::Escape, ctx);
            assert!(!view.is_naming_new_group);
            view.handle_action(&SshProfileTreeAction::NewGroup, ctx);
            view.new_group_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text(" Lab ", ctx));
        });
        view.update(&mut app, |view, ctx| {
            view.handle_new_group_editor_event(&EditorEvent::Enter, ctx);
            assert!(!view.is_naming_new_group);
        });
        let lab = view.read(&app, |view, app| {
            let document = SshProfiles::as_ref(app).document();
            let lab = document
                .groups
                .iter()
                .find(|group| group.name == "Lab")
                .expect("the group was created")
                .id
                .clone();
            assert!(outline(view).contains(&format!("0:[{lab}]")));
            lab
        });

        // An empty group goes after one question.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::AskDeleteGroup(lab.clone()), ctx);
            assert!(matches!(
                view.confirmation,
                Some(Confirmation::DeleteGroup { .. })
            ));
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::Confirm(ConfirmationChoice::Proceed),
                ctx,
            );
            assert_eq!(view.confirmation, None);
        });
        view.read(&app, |_, app| {
            assert!(SshProfiles::as_ref(app).document().group(&lab).is_none());
        });

        // "Keep" keeps the group; a group with profiles asks what becomes of them, and
        // moving them leaves them without a group.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::AskDeleteGroup("w".into()), ctx);
            view.handle_action(
                &SshProfileTreeAction::Confirm(ConfirmationChoice::Decline),
                ctx,
            );
            assert_eq!(view.confirmation, None);
        });
        view.read(&app, |_, app| {
            assert!(SshProfiles::as_ref(app).document().group("w").is_some());
        });
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::AskDeleteGroup("w".into()), ctx);
            view.handle_action(
                &SshProfileTreeAction::Confirm(ConfirmationChoice::Proceed),
                ctx,
            );
            assert_eq!(
                view.confirmation,
                Some(Confirmation::DeleteGroupProfiles { id: "w".into() })
            );
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::Confirm(ConfirmationChoice::Decline),
                ctx,
            );
        });
        view.read(&app, |view, app| {
            let document = SshProfiles::as_ref(app).document();
            assert!(document.group("w").is_none());
            assert_eq!(document.profiles.len(), 3);
            assert!(
                document
                    .profiles
                    .iter()
                    .all(|profile| profile.group.is_empty())
            );
            assert_eq!(
                outline(view),
                [
                    "0:[ungrouped]",
                    "1:p-api",
                    "1:p-solo",
                    "1:p-web",
                    "0:[imported-from-ssh-config]",
                    "1:openssh-config:box",
                ]
            );
        });
    });
}

#[test]
fn opening_a_whole_group_asks_first_and_leaves_built_in_profiles_out() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (window_id, view) = open_tree(&mut app, &directory, document());
        view.update(&mut app, |view, ctx| {
            // One profile opens at once.
            view.handle_action(
                &SshProfileTreeAction::OpenAllInGroup("ungrouped".into()),
                ctx,
            );
            assert_eq!(launched(view), [("p-solo".to_string(), true)]);
            // A group of built-in profiles opens nothing.
            view.handle_action(
                &SshProfileTreeAction::OpenAllInGroup("imported-from-ssh-config".into()),
                ctx,
            );
            assert_eq!(launched(view).len(), 1);
            assert_eq!(view.confirmation, None);

            view.handle_action(&SshProfileTreeAction::OpenAllInGroup("w".into()), ctx);
            assert!(matches!(
                &view.confirmation,
                Some(Confirmation::OpenAll { profiles, .. }) if profiles.len() == 2
            ));
            assert_eq!(launched(view).len(), 1);
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::Confirm(ConfirmationChoice::Proceed),
                ctx,
            );
            assert_eq!(
                launched(view),
                [
                    ("p-solo".to_string(), true),
                    ("p-api".to_string(), true),
                    ("p-web".to_string(), true)
                ]
            );
        });
    });
}

#[test]
fn a_tree_without_profiles_offers_to_make_one() {
    App::test((), |mut app| async move {
        crate::i18n::init(Some("en"));
        initialize_settings_for_tests(&mut app);
        app.add_singleton_model(|_| Appearance::mock());
        app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().to_path_buf();
        app.add_singleton_model(move |_| {
            SshProfiles::for_test_with(&path, ProfilesDocument::default(), vec![template_profile()])
        });
        app.add_singleton_model(crate::ssh_profiles::ZmxSessions::new);
        let (window_id, view) = app.add_window(WindowStyle::NotStealFocus, SshProfileTree::new);
        view.read(&app, |view, _| assert!(view.is_empty));
        build_scene(&mut app, window_id);

        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::NewProfile, ctx);
            let Some(WorkspaceAction::EditSshProfile(target)) = view.dispatched.last() else {
                panic!("expected the editor to be opened");
            };
            let SshEditTarget::Profile(profile) = &**target else {
                panic!("expected a profile");
            };
            // The template's settings, with no name and no id yet.
            assert_eq!((profile.id.as_str(), profile.name.as_str()), ("", ""));
            assert_eq!(profile.settings.port, Some(22));
            assert!(!profile.is_template);
        });
    });
}

#[test]
fn escape_is_bound_only_while_a_question_is_asked() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let (_, view) = open_tree(&mut app, &directory, document());
        let asking = |app: &App| {
            view.read(app, |view, app| {
                view.keymap_context(app).set.contains(ASKING_CONTEXT)
            })
        };

        assert!(!asking(&app));
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfileTreeAction::AskDeleteProfile("p-web".into()), ctx);
        });
        assert!(asking(&app));
        // What Escape is bound to leaves the question and the profile.
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfileTreeAction::Confirm(ConfirmationChoice::Dismiss),
                ctx,
            );
            assert!(view.confirmation.is_none());
        });
        assert!(!asking(&app));
        app.read(|app| {
            assert!(
                SshProfiles::as_ref(app)
                    .document()
                    .profile("p-web")
                    .is_some()
            );
        });
    });
}
