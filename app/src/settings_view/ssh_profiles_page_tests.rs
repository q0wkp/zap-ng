// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use pathfinder_geometry::vector::vec2f;
use warpui::platform::WindowStyle;
use warpui::{App, EntityIdSet, WindowId, WindowInvalidation};
use zap_ng_ssh_manager::profiles::{Profile, TEMPLATE_PROFILE_ID, template_profile};
use zap_ng_ssh_manager::{SecretKind, SshSecretStore};

use super::*;
use crate::settings_view::keybindings::KeybindingChangedNotifier;
use crate::ssh_profiles::test_support::MemorySecretStore;
use crate::test_util::settings::initialize_settings_for_tests;

fn stored(id: &str, name: &str, group: &str, host: &str) -> Profile {
    let mut profile = Profile {
        id: id.into(),
        name: name.into(),
        group: group.into(),
        ..Default::default()
    };
    profile.settings.host = Some(host.into());
    profile
}

fn imported(alias: &str) -> Profile {
    Profile {
        id: format!("openssh-config:{alias}"),
        name: format!("{alias} (.ssh/config)"),
        group: IMPORTED_GROUP_NAME.into(),
        is_builtin: true,
        openssh_alias: Some(alias.into()),
        ..Default::default()
    }
}

fn profile_row(origin: ProfileOrigin, hidden: bool) -> ProfileRow {
    ProfileRow {
        profile: Profile::default(),
        description: String::new(),
        color: String::new(),
        depth: 1,
        hidden,
        origin,
    }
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
        presenter.build_scene(vec2f(900., 700.), 1., None, ctx);
    });
}

/// A window on the page, over these profiles: `solo` in no group, `web` and `db` in the
/// group `prod`, the empty group `spare`, and `bastion` from `~/.ssh/config`.
fn open_page(
    app: &mut App,
    directory: &tempfile::TempDir,
    secrets: &MemorySecretStore,
) -> (WindowId, ViewHandle<SshProfilesPageView>) {
    crate::i18n::init(Some("en"));
    initialize_settings_for_tests(app);
    app.add_singleton_model(|_| Appearance::mock());
    app.add_singleton_model(|_| KeybindingChangedNotifier::mock());
    let path = directory.path().to_path_buf();
    let store = secrets.clone();
    app.add_singleton_model(move |ctx| {
        let mut profiles = SshProfiles::for_test(
            &path,
            vec![template_profile(), imported("bastion")],
            Box::new(store),
        );
        profiles.update(ctx, |document| {
            for (id, name) in [("g-prod", "prod"), ("g-spare", "spare")] {
                document.groups.push(ProfileGroup {
                    id: id.into(),
                    name: name.into(),
                    ..Default::default()
                });
            }
            document.profiles = vec![
                stored("p-solo", "solo", "", "solo.lan"),
                stored("p-web", "web", "g-prod", "web.lan"),
                stored("p-db", "db", "g-prod", "db.lan"),
            ];
        });
        profiles
    });
    app.add_window(WindowStyle::NotStealFocus, SshProfilesPageView::new)
}

/// The rows as short strings: a group's id with its count, a profile's name.
fn outline(view: &SshProfilesPageView) -> Vec<String> {
    view.rows
        .iter()
        .map(|row| match row {
            ListRow::Group(group) => format!("{}({})", group.id, group.count),
            ListRow::Profile(row) => row.profile.name.clone(),
        })
        .collect()
}

#[test]
fn a_profiles_menu_offers_what_can_be_done_with_it() {
    use ProfileMenuEntry::*;
    assert_eq!(
        profile_menu_entries(&profile_row(ProfileOrigin::Stored, false)),
        [
            Edit,
            Run,
            RunInSplitPane,
            Sftp,
            Duplicate,
            Memory,
            Hide,
            Delete
        ]
    );
    assert_eq!(
        profile_menu_entries(&profile_row(ProfileOrigin::Stored, true)),
        [
            Edit,
            Run,
            RunInSplitPane,
            Sftp,
            Duplicate,
            Memory,
            Show,
            Delete
        ]
    );
    // A profile that is not the user's own is copied, never deleted. A host of
    // `~/.ssh/config` has a memory; the program's template is no host.
    assert_eq!(
        profile_menu_entries(&profile_row(ProfileOrigin::Imported, false)),
        [Run, RunInSplitPane, Sftp, NewFromThis, Memory, Hide]
    );
    assert_eq!(
        profile_menu_entries(&profile_row(ProfileOrigin::BuiltIn, true)),
        [Run, RunInSplitPane, Sftp, NewFromThis, Show]
    );
}

#[test]
fn a_profiles_menu_runs_it_in_a_split_pane_under_the_trees_name() {
    crate::i18n::init(Some("en"));
    let mut row = profile_row(ProfileOrigin::Imported, false);
    row.profile.id = "openssh-config:box".into();
    let items = SshProfilesPageView::profile_menu_items(&row);
    let labels: Vec<_> = items
        .iter()
        .filter_map(|item| match item {
            MenuItem::Item(fields) => Some(fields.label().to_string()),
            _ => None,
        })
        .collect();
    // Right under "Run", as in the tree's menu.
    assert_eq!(
        labels,
        [
            "Run",
            "Run in split pane",
            "SFTP",
            "New profile from this one",
            "Edit memory",
            "Hide"
        ]
    );
    let MenuItem::Item(split) = &items[1] else {
        panic!("expected an item");
    };
    assert!(matches!(
        split.on_select_action(),
        Some(SshProfilesPageAction::LaunchInSplitPane(id)) if id == "openssh-config:box"
    ));
}

#[test]
fn the_recent_count_is_a_number_within_its_range() {
    assert_eq!(parse_recent_count("0"), Some(0));
    assert_eq!(parse_recent_count(" 7 "), Some(7));
    assert_eq!(
        parse_recent_count(&MAX_RECENT_PROFILES.to_string()),
        Some(MAX_RECENT_PROFILES)
    );
    assert_eq!(
        parse_recent_count(&(MAX_RECENT_PROFILES + 1).to_string()),
        None
    );
    assert_eq!(parse_recent_count(""), None);
    assert_eq!(parse_recent_count("-1"), None);
    assert_eq!(parse_recent_count("three"), None);
}

#[test]
fn the_page_lists_filters_and_folds_the_profiles() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let secrets = MemorySecretStore::default();
        let (window_id, view) = open_page(&mut app, &directory, &secrets);

        view.read(&app, |view, _| {
            assert_eq!(
                outline(view),
                [
                    "ungrouped(1)",
                    "solo",
                    "g-prod(2)",
                    "db",
                    "web",
                    "g-spare(0)",
                    "imported-from-ssh-config(1)",
                    "bastion (.ssh/config)",
                ]
            );
        });
        build_scene(&mut app, window_id);

        // Folding a group is remembered by the model, and the list follows it.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::ToggleGroup("g-prod".into()), ctx);
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            assert!(profiles.state().is_collapsed("g-prod"));
        });
        view.read(&app, |view, _| {
            assert!(!outline(view).contains(&"web".to_string()));
        });

        // A filter lists the match inside the folded group, and leaves it folded.
        view.update(&mut app, |view, ctx| {
            view.filter_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text("WEB", ctx));
        });
        view.read(&app, |view, _| {
            assert_eq!(view.filter, "WEB");
            assert_eq!(outline(view), ["g-prod(2)", "web"]);
        });
        // A click on a group changes nothing while the filter shows every group open.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::ToggleGroup("g-prod".into()), ctx);
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            assert!(profiles.state().is_collapsed("g-prod"));
        });
        build_scene(&mut app, window_id);

        view.update(&mut app, |view, ctx| {
            view.filter_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text("", ctx));
        });
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::ToggleGroup("g-prod".into()), ctx);
        });
        view.read(&app, |view, _| {
            assert!(outline(view).contains(&"web".to_string()));
        });
    });
}

#[test]
fn a_profile_is_hidden_and_deleted_with_its_secret() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let secrets = MemorySecretStore::default();
        secrets.set("p-web", SecretKind::Password, "pw").unwrap();
        secrets.set("p-db", SecretKind::Password, "kept").unwrap();
        let (window_id, view) = open_page(&mut app, &directory, &secrets);

        // Hidden, the profile stays in this list, marked.
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfilesPageAction::SetHidden {
                    id: "p-web".into(),
                    hidden: true,
                },
                ctx,
            );
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            assert!(profiles.document().is_hidden("p-web"));
        });
        view.read(&app, |view, _| {
            assert!(view.profile_row("p-web").unwrap().hidden);
        });
        build_scene(&mut app, window_id);

        // Deleting asks first, and keeping changes nothing.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::DeleteProfile("p-web".into()), ctx);
            assert_eq!(
                view.confirmation,
                Some(Confirmation::DeleteProfile {
                    id: "p-web".into(),
                    name: "web".into()
                })
            );
        });
        build_scene(&mut app, window_id);
        // Escape is bound to "Keep" while the question is asked, and only then.
        view.read(&app, |view, app| {
            assert!(view.keymap_context(app).set.contains(ASKING_CONTEXT));
        });
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::ConfirmDecline, ctx);
            assert_eq!(view.confirmation, None);
        });
        view.read(&app, |view, app| {
            assert!(!view.keymap_context(app).set.contains(ASKING_CONTEXT));
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            assert!(profiles.document().profile("p-web").is_some());
        });
        assert_eq!(secrets.count(), 2);

        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::DeleteProfile("p-web".into()), ctx);
            view.handle_action(&SshProfilesPageAction::ConfirmAccept, ctx);
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            assert!(profiles.document().profile("p-web").is_none());
            assert!(!profiles.document().is_hidden("p-web"));
        });
        assert!(
            secrets
                .get("p-web", SecretKind::Password)
                .unwrap()
                .is_none()
        );
        assert!(secrets.get("p-db", SecretKind::Password).unwrap().is_some());
        view.read(&app, |view, _| assert!(view.profile_row("p-web").is_none()));

        // A profile from ~/.ssh/config is not the user's to delete.
        view.update(&mut app, |view, ctx| {
            view.handle_action(
                &SshProfilesPageAction::DeleteProfile("openssh-config:bastion".into()),
                ctx,
            );
            assert_eq!(view.confirmation, None);
        });
    });
}

#[test]
fn a_group_is_created_and_deleted_with_or_without_its_profiles() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let secrets = MemorySecretStore::default();
        secrets.set("p-db", SecretKind::Password, "pw").unwrap();
        let (window_id, view) = open_page(&mut app, &directory, &secrets);

        // A new group is named in the page.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::NewGroup, ctx);
            assert!(view.naming_group);
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.group_name_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text(" staging ", ctx));
            view.handle_action(&SshProfilesPageAction::CommitGroupName, ctx);
            assert!(!view.naming_group);
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            let group = profiles
                .document()
                .groups
                .iter()
                .find(|group| group.name == "staging")
                .expect("the group was created");
            assert!(!group.id.is_empty());
        });

        // An empty group goes after one question.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::DeleteGroup("g-spare".into()), ctx);
            view.handle_action(&SshProfilesPageAction::ConfirmAccept, ctx);
            assert_eq!(view.confirmation, None);
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            assert!(profiles.document().group("g-spare").is_none());
        });

        // A group with profiles asks what becomes of them; moving them out is also what
        // dismissing the question does.
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::DeleteGroup("g-prod".into()), ctx);
            view.handle_action(&SshProfilesPageAction::ConfirmAccept, ctx);
            assert_eq!(
                view.confirmation,
                Some(Confirmation::GroupProfiles {
                    id: "g-prod".into()
                })
            );
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::ConfirmDecline, ctx);
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            let document = profiles.document();
            assert!(document.group("g-prod").is_none());
            assert_eq!(document.profile("p-db").unwrap().group, "");
            assert_eq!(document.profile("p-web").unwrap().group, "");
        });
        assert_eq!(secrets.count(), 1);
    });
}

#[test]
fn the_advanced_options_are_written_to_the_profiles() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let secrets = MemorySecretStore::default();
        let (window_id, view) = open_page(&mut app, &directory, &secrets);

        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::SelectTab(PageTab::Advanced), ctx);
        });
        build_scene(&mut app, window_id);

        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::ToggleShowBuiltinProfiles, ctx);
            view.handle_action(&SshProfilesPageAction::ToggleWarnOnClose, ctx);
            view.handle_action(&SshProfilesPageAction::ToggleVerifyHostKeys, ctx);
        });
        // Typed one field at a time, as a person does.
        view.update(&mut app, |view, ctx| {
            view.recent_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text("7", ctx));
        });
        view.update(&mut app, |view, ctx| {
            view.agent_path_editor.update(ctx, |editor, ctx| {
                editor.set_buffer_text("/run/agent.sock", ctx)
            });
        });
        view.update(&mut app, |view, ctx| {
            view.x11_display_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text(":1", ctx));
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            let options = &profiles.document().options;
            assert!(!options.show_builtin_profiles);
            assert!(options.warn_on_close);
            assert!(!options.verify_host_keys);
            assert_eq!(options.show_recent_profiles, 7);
            assert_eq!(options.agent_path, "/run/agent.sock");
            assert_eq!(options.x11_display, ":1");
        });
        // The options are in the file, not only in memory.
        let written = zap_ng_ssh_manager::profiles::load_profiles(
            &directory
                .path()
                .join(zap_ng_ssh_manager::profiles::SSH_DIRECTORY_NAME),
        )
        .unwrap();
        assert_eq!(written.options.show_recent_profiles, 7);

        // A number the option does not take leaves it as it is.
        view.update(&mut app, |view, ctx| {
            view.recent_editor
                .update(ctx, |editor, ctx| editor.set_buffer_text("", ctx));
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            assert_eq!(profiles.document().options.show_recent_profiles, 7);
        });

        // The defaults of every profile are emptied after a question.
        app.update(|ctx| {
            SshProfiles::handle(ctx).update(ctx, |profiles, ctx| {
                profiles.update(ctx, |document| document.defaults.port = Some(2200));
            });
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::RestoreGlobalDefaults, ctx);
            assert_eq!(view.confirmation, Some(Confirmation::RestoreDefaults));
            view.handle_action(&SshProfilesPageAction::ConfirmAccept, ctx);
        });
        app.read(|ctx| {
            let profiles = SshProfiles::as_ref(ctx);
            assert!(profiles.document().defaults.is_empty());
        });
    });
}

#[test]
fn connecting_and_editing_are_handed_to_the_workspace() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let secrets = MemorySecretStore::default();
        let (window_id, view) = open_page(&mut app, &directory, &secrets);

        view.read(&app, |view, app| {
            // Connecting from the settings leaves the recent profiles alone.
            match view.workspace_action(&SshProfilesPageAction::Launch("p-web".into()), app) {
                Some(WorkspaceAction::LaunchSshProfile {
                    profile,
                    note_recent,
                }) => {
                    assert_eq!(profile.id, "p-web");
                    assert!(!note_recent);
                }
                other => panic!("unexpected action: {other:?}"),
            }
            // So does connecting in a split pane, which the workspace splits off the settings.
            match view.workspace_action(
                &SshProfilesPageAction::LaunchInSplitPane("p-web".into()),
                app,
            ) {
                Some(WorkspaceAction::LaunchSshProfileInSplitPane {
                    profile,
                    note_recent,
                }) => {
                    assert_eq!(profile.id, "p-web");
                    assert!(!note_recent);
                }
                other => panic!("unexpected action: {other:?}"),
            }

            // A stored profile is edited in place.
            match view.workspace_action(&SshProfilesPageAction::ClickProfile("p-web".into()), app) {
                Some(WorkspaceAction::EditSshProfile(target)) => match *target {
                    SshEditTarget::Profile(profile) => assert_eq!(profile.id, "p-web"),
                    other => panic!("unexpected target: {other:?}"),
                },
                other => panic!("unexpected action: {other:?}"),
            }
            // One read from ~/.ssh/config is not.
            assert!(
                view.workspace_action(
                    &SshProfilesPageAction::ClickProfile("openssh-config:bastion".into()),
                    app
                )
                .is_none()
            );

            let new_from = |id: &str| match view
                .workspace_action(&SshProfilesPageAction::NewProfileFrom(id.into()), app)
            {
                Some(WorkspaceAction::EditSshProfile(target)) => match *target {
                    SshEditTarget::Profile(profile) => profile,
                    other => panic!("unexpected target: {other:?}"),
                },
                other => panic!("unexpected action: {other:?}"),
            };
            // A copy is a new profile: no id yet, and a name that says what it copies.
            let copy = new_from("p-web");
            assert_eq!((copy.id.as_str(), copy.name.as_str()), ("", "web copy"));
            let from_imported = new_from("openssh-config:bastion");
            assert_eq!(from_imported.name, "bastion (.ssh/config)");
            assert!(!from_imported.is_builtin);
            assert_eq!(new_from(TEMPLATE_PROFILE_ID).name, "");

            match view.workspace_action(&SshProfilesPageAction::EditGroup("g-prod".into()), app) {
                Some(WorkspaceAction::EditSshProfile(target)) => match *target {
                    SshEditTarget::Group(group) => assert_eq!(group.name, "prod"),
                    other => panic!("unexpected target: {other:?}"),
                },
                other => panic!("unexpected action: {other:?}"),
            }
            assert!(matches!(
                view.workspace_action(&SshProfilesPageAction::EditGlobalDefaults, app),
                Some(WorkspaceAction::EditSshProfile(target))
                    if matches!(*target, SshEditTarget::GlobalDefaults)
            ));
        });

        // A click on a profile that cannot be edited opens its menu, which offers a new
        // profile made from it; so do the "New" button and its second step.
        view.update(&mut app, |view, ctx| {
            let id = "openssh-config:bastion".to_string();
            view.handle_action(&SshProfilesPageAction::ClickProfile(id.clone()), ctx);
            assert_eq!(view.menu_anchor, Some(MenuAnchor::Profile(id)));
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::ToggleNewMenu, ctx);
            assert_eq!(view.menu_anchor, Some(MenuAnchor::New));
        });
        build_scene(&mut app, window_id);
        view.update(&mut app, |view, ctx| {
            view.handle_action(&SshProfilesPageAction::NewProfile, ctx);
            assert!(view.base_menu_open);
            assert_eq!(view.menu_anchor, None);
            // The template under its heading, then a heading and the four profiles.
            assert_eq!(view.base_menu_items(ctx).len(), 7);
        });
        build_scene(&mut app, window_id);
    });
}

#[test]
fn the_toolbar_hide_delay_is_a_number_of_milliseconds_within_its_range() {
    assert_eq!(parse_hide_delay_ms("0"), Some(0));
    assert_eq!(parse_hide_delay_ms(" 500 "), Some(500));
    assert_eq!(parse_hide_delay_ms("10000"), Some(10_000));
    assert_eq!(parse_hide_delay_ms("10001"), None);
    assert_eq!(parse_hide_delay_ms(""), None);
    assert_eq!(parse_hide_delay_ms("soon"), None);
}
