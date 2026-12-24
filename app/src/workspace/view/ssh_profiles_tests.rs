// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use settings::Setting as _;
use warp_features::FeatureFlag;
use warpui::{App, SingletonEntity, TypedActionView, ViewHandle};
use zap_ng_ssh_manager::profiles::Profile;

use crate::settings::SshSettings;
use crate::settings_view::SettingsSection;
use crate::ssh_profiles::{SshLaunchPlacement, SshPromptEvent, SshSessionToolbar, SshSessions};
use crate::terminal::TerminalView;
use crate::workspace::tab_settings::{TabSettings, WorkspaceDecorationVisibility};
use crate::workspace::view::tests::{initialize_app, mock_workspace};
use crate::workspace::{Workspace, WorkspaceAction};

/// A profile that names its user, and so connects without asking.
fn profile(id: &str) -> Profile {
    profile_of_user(id, "pi")
}

/// A profile whose user is set to nobody: who to log in as is asked first. (A profile that
/// leaves the setting out takes the default user instead.)
fn anonymous_profile(id: &str) -> Profile {
    profile_of_user(id, "")
}

fn profile_of_user(id: &str, user: &str) -> Profile {
    let mut profile = Profile {
        id: id.into(),
        name: id.into(),
        ..Default::default()
    };
    profile.settings.host = Some("web.lan".into());
    profile.settings.user = Some(user.into());
    profile
}

/// The number of tabs, and of panes in the active one.
fn layout(app: &App, workspace: &ViewHandle<Workspace>) -> (usize, usize) {
    workspace.read(app, |workspace, ctx| {
        (
            workspace.tab_count(),
            workspace.active_tab_pane_group().as_ref(ctx).pane_count(),
        )
    })
}

/// The terminal of the active tab's focused pane.
fn focused_terminal(app: &App, workspace: &ViewHandle<Workspace>) -> ViewHandle<TerminalView> {
    workspace.read(app, |workspace, ctx| {
        let pane_group = workspace.active_tab_pane_group().as_ref(ctx);
        pane_group
            .terminal_view_from_pane_id(pane_group.focused_pane_id(ctx), ctx)
            .expect("the focused pane is a terminal")
    })
}

/// The id of the profile whose session was started in `terminal`, with its ssh's questions
/// answered for it.
fn session_profile(app: &App, terminal: &ViewHandle<TerminalView>) -> Option<String> {
    let id = terminal.id();
    app.read(|ctx| {
        SshSessions::as_ref(ctx).session(id)?;
        terminal
            .as_ref(ctx)
            .launched_ssh_profile()
            .map(|launch| launch.profile_id.clone())
    })
}

#[test]
fn a_profile_run_in_a_split_pane_connects_beside_the_focused_terminal() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        assert_eq!(layout(&app, &workspace), (1, 1));
        let first = focused_terminal(&app, &workspace);

        workspace.update(&mut app, |workspace, ctx| {
            workspace.launch_ssh_profile_in_split_pane(&profile("p-web"), true, ctx);
        });

        // The tab is the same one, with a second pane that has the focus and the session.
        assert_eq!(layout(&app, &workspace), (1, 2));
        let split = focused_terminal(&app, &workspace);
        assert_ne!(split.id(), first.id());
        assert_eq!(session_profile(&app, &split).as_deref(), Some("p-web"));
        assert_eq!(session_profile(&app, &first), None);
    });
}

#[test]
fn a_profile_run_the_plain_way_opens_a_tab() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);

        workspace.update(&mut app, |workspace, ctx| {
            workspace.launch_ssh_profile(&profile("p-web"), true, ctx);
        });

        assert_eq!(layout(&app, &workspace), (2, 1));
        let terminal = focused_terminal(&app, &workspace);
        assert_eq!(session_profile(&app, &terminal).as_deref(), Some("p-web"));
    });
}

#[test]
fn a_profile_run_in_a_split_pane_connects_beside_the_settings() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        workspace.update(&mut app, |workspace, ctx| {
            workspace.show_settings_with_section(Some(SettingsSection::SshProfiles), ctx);
        });
        let before = layout(&app, &workspace);
        let settings = workspace.read(&app, |workspace, ctx| {
            let focused = workspace
                .active_tab_pane_group()
                .as_ref(ctx)
                .focused_pane_id(ctx);
            assert!(
                focused.as_terminal_pane_id().is_none(),
                "the settings have the focus"
            );
            focused
        });

        workspace.update(&mut app, |workspace, ctx| {
            workspace.launch_ssh_profile_in_split_pane(&profile("p-web"), false, ctx);
        });

        // No tab is added: the settings stay where they are, with the session in a new pane
        // to their right that has the focus.
        assert_eq!(layout(&app, &workspace), (before.0, before.1 + 1));
        let split = focused_terminal(&app, &workspace);
        assert_eq!(session_profile(&app, &split).as_deref(), Some("p-web"));
        workspace.read(&app, |workspace, ctx| {
            let pane_group = workspace.active_tab_pane_group().as_ref(ctx);
            let panes = pane_group.visible_pane_ids();
            let settings_at = panes.iter().position(|pane| *pane == settings);
            let split_at = panes
                .iter()
                .position(|pane| *pane == pane_group.focused_pane_id(ctx));
            assert!(settings_at.is_some(), "the settings pane is still there");
            assert_eq!(split_at, settings_at.map(|index| index + 1));
        });
    });
}

#[test]
fn a_profile_run_in_a_split_pane_from_the_settings_page_splits_beside_them() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        workspace.update(&mut app, |workspace, ctx| {
            workspace.show_settings_with_section(Some(SettingsSection::SshProfiles), ctx);
        });
        let before = layout(&app, &workspace);

        // What the settings page's menu item asks of the workspace.
        workspace.update(&mut app, |workspace, ctx| {
            workspace.handle_action(
                &WorkspaceAction::LaunchSshProfileInSplitPane {
                    profile: Box::new(profile("p-web")),
                    note_recent: false,
                },
                ctx,
            );
        });

        assert_eq!(layout(&app, &workspace), (before.0, before.1 + 1));
        let split = focused_terminal(&app, &workspace);
        assert_eq!(session_profile(&app, &split).as_deref(), Some("p-web"));
    });
}

#[test]
fn a_profile_that_cannot_connect_leaves_no_split_pane_behind() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        // A profile without a host has nothing to connect to.
        let mut hostless = profile("p-nowhere");
        hostless.settings.host = None;

        workspace.update(&mut app, |workspace, ctx| {
            workspace.launch_ssh_profile_in_split_pane(&hostless, true, ctx);
        });

        assert_eq!(layout(&app, &workspace), (1, 1));
    });
}

#[test]
fn a_profile_that_asks_for_its_user_still_lands_in_the_split_pane() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);

        workspace.update(&mut app, |workspace, ctx| {
            workspace.launch_ssh_profile_in_split_pane(&anonymous_profile("p-anon"), true, ctx);
        });
        // Nothing opens before the user is named.
        assert_eq!(layout(&app, &workspace), (1, 1));
        let request = workspace.read(&app, |workspace, ctx| {
            workspace
                .ssh_prompt
                .as_ref(ctx)
                .shown_username_request()
                .cloned()
                .expect("the user name is asked for")
        });
        assert_eq!(request.placement, SshLaunchPlacement::SplitPane);

        workspace.update(&mut app, |workspace, ctx| {
            workspace.handle_ssh_prompt_event(
                &SshPromptEvent::Username {
                    request: Box::new(request),
                    user: Some("pi".into()),
                },
                ctx,
            );
        });

        assert_eq!(layout(&app, &workspace), (1, 2));
        let split = focused_terminal(&app, &workspace);
        let asked_user = split.read(&app, |view, _| {
            view.launched_ssh_profile()
                .and_then(|launch| launch.asked_user.clone())
        });
        assert_eq!(asked_user.as_deref(), Some("pi"));
        assert_eq!(session_profile(&app, &split).as_deref(), Some("p-anon"));
    });
}

/// The session toolbar of the active tab's focused pane.
fn focused_toolbar(app: &App, workspace: &ViewHandle<Workspace>) -> ViewHandle<SshSessionToolbar> {
    focused_terminal(app, workspace).read(app, |terminal, _| {
        terminal
            .ssh_session_toolbar()
            .cloned()
            .expect("the focused pane runs an SSH session")
    })
}

#[test]
fn the_focused_panes_toolbar_keeps_a_tab_bar_that_hides_by_itself() {
    let _full_screen_zen_mode_guard = FeatureFlag::FullScreenZenMode.override_enabled(true);

    App::test((), |mut app| async move {
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        let shown = |app: &App| workspace.read(app, |workspace, ctx| workspace.shows_tab_bar(ctx));
        let pin = |app: &mut App, pinned: bool| {
            SshSettings::handle(app).update(app, |settings, ctx| {
                settings
                    .pin_session_toolbar
                    .set_value(pinned, ctx)
                    .expect("the setting is stored");
            });
        };
        // The toolbar is always shown by default.
        pin(&mut app, false);
        workspace.update(&mut app, |workspace, ctx| {
            workspace.should_show_ai_assistant_warm_welcome = false;
            TabSettings::handle(ctx).update(ctx, |settings, ctx| {
                settings
                    .workspace_decoration_visibility
                    .set_value(WorkspaceDecorationVisibility::OnHover, ctx)
                    .expect("the setting is stored");
            });
            workspace.launch_ssh_profile_in_split_pane(&profile("p-web"), true, ctx);
        });
        assert!(!shown(&app));

        let toolbar = focused_toolbar(&app, &workspace);
        toolbar.read(&app, |toolbar, _| toolbar.hold_tab_bar_for_test());
        assert!(shown(&app));

        // Another pane takes the focus: its own toolbar is not out.
        workspace.update(&mut app, |workspace, ctx| {
            workspace.launch_ssh_profile_in_split_pane(&profile("p-db"), true, ctx);
        });
        assert!(!shown(&app));

        // A toolbar that is always shown keeps nothing, and has let go of what it kept.
        let toolbar = focused_toolbar(&app, &workspace);
        toolbar.read(&app, |toolbar, _| toolbar.hold_tab_bar_for_test());
        assert!(shown(&app));
        for pinned in [true, false] {
            pin(&mut app, pinned);
            assert!(!shown(&app));
        }
    });
}
