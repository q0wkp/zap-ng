// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use settings::Setting as _;
use warp_core::user_preferences::GetUserPreferences as _;
use warpui::{App, SingletonEntity as _};

use super::*;
use crate::settings::{SshExtensionChoice, SshSettings};
use crate::terminal::view::OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY;
use crate::workspace::view::tests::{initialize_app, mock_workspace};

fn place(id: &str) -> usize {
    choices::ALL
        .iter()
        .position(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("no entry {id}"))
}

fn page(app: &mut App) -> ViewHandle<RememberedChoicesPageView> {
    initialize_app(app);
    let workspace = mock_workspace(app);
    workspace.update(app, |_, ctx| {
        ctx.add_typed_action_view(RememberedChoicesPageView::new)
    })
}

#[test]
fn a_row_with_hosts_opens_up_and_forgets_one_host_at_a_time() {
    App::test((), |mut app| async move {
        let page = page(&mut app);
        let row = place("ssh-extension-by-host");
        SshSettings::handle(&app).update(&mut app, |settings, ctx| {
            for host in ["me@one.example", "me@two.example"] {
                settings.remember_extension_choice(host, Some(SshExtensionChoice::None), ctx);
            }
        });
        page.update(&mut app, |page, ctx| {
            assert_eq!(page.rows[row].lines.len(), 2);
            assert!(!page.rows[row].is_open);
            page.handle_action(&RememberedChoicesPageAction::ToggleLines(row), ctx);
            assert!(page.rows[row].is_open);
            page.render(ctx);
            page.handle_action(
                &RememberedChoicesPageAction::RestoreLine { row, line: 0 },
                ctx,
            );
        });
        page.update(&mut app, |page, ctx| {
            assert_eq!(page.rows[row].lines.len(), 1);
            assert_eq!(page.rows[row].lines[0].name, "me@two.example");
            page.handle_action(
                &RememberedChoicesPageAction::RestoreLine { row, line: 0 },
                ctx,
            );
        });
        page.read(&app, |page, _| {
            // Nothing is left to open.
            assert_eq!(page.rows[row].state, State::Open);
            assert!(!page.rows[row].is_open);
        });
    });
}

#[test]
fn what_the_private_store_holds_is_read_when_the_page_is_opened() {
    App::test((), |mut app| async move {
        let page = page(&mut app);
        let row = place("osc52-clipboard-access");
        page.update(&mut app, |page, ctx| {
            assert_eq!(page.rows[row].state, State::Open);
            ctx.private_user_preferences()
                .write_value(OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY, "true".to_owned())
                .unwrap();
            page.on_page_selected(false, ctx);
            assert!(page.rows[row].state.is_kept());
        });
    });
}

#[test]
fn the_name_of_the_section_is_read_back() {
    let section = SettingsSection::ConfirmationsAndTips;
    assert_eq!("ConfirmationsAndTips".parse(), Ok(section));
    assert_eq!(format!("{section:?}").parse(), Ok(section));
}

#[test]
fn resetting_the_tutorials_opens_the_walkthrough_and_the_tabs_go_back_after_it() {
    App::test((), |mut app| async move {
        use warp_features::FeatureFlag;

        use crate::workspace::OneTimeModalModel;
        use crate::workspace::tab_settings::TabSettings;

        let _flags = [
            FeatureFlag::HOAOnboardingFlow,
            FeatureFlag::HOANotifications,
            FeatureFlag::VerticalTabs,
            FeatureFlag::TabConfigs,
        ]
        .map(|flag| flag.override_enabled(true));
        initialize_app(&mut app);
        let workspace = mock_workspace(&mut app);
        TabSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings.use_vertical_tabs.set_value(false, ctx).unwrap();
        });
        let (window_id, page) = workspace.update(&mut app, |_, ctx| {
            (
                ctx.window_id(),
                ctx.add_typed_action_view(RememberedChoicesPageView::new),
            )
        });
        OneTimeModalModel::handle(&app).update(&mut app, |model, ctx| {
            model.update_target_window_id(window_id, ctx);
        });

        // Twice: it opens as often as it is asked for.
        for _ in 0..2 {
            page.update(&mut app, |page, ctx| {
                page.handle_action(&RememberedChoicesPageAction::ResetTutorials, ctx);
            });
            workspace.read(&app, |workspace, ctx| {
                assert!(workspace.shows_hoa_onboarding());
                assert!(*TabSettings::as_ref(ctx).use_vertical_tabs);
            });
            workspace.update(&mut app, |workspace, ctx| {
                workspace.dismiss_hoa_onboarding(ctx);
            });
            workspace.read(&app, |workspace, ctx| {
                assert!(!workspace.shows_hoa_onboarding());
                assert!(!*TabSettings::as_ref(ctx).use_vertical_tabs);
            });
        }
    });
}
