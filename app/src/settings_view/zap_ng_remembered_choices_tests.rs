// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::{HashMap, HashSet};

use warpui::App;

use super::*;
use crate::test_util::settings::initialize_settings_for_tests;

fn entry(id: &str) -> &'static RememberedChoice {
    ALL.iter()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("no entry {id}"))
}

/// The entries that need nothing but the settings. Left out: the agent's permissions, kept in
/// the execution profiles, which these tests do not set up, and the import plugin's two
/// questions, kept in the `zap-ng.toml` of whoever runs the tests.
fn settings_entries() -> impl Iterator<Item = &'static RememberedChoice> {
    ALL.iter().filter(|entry| {
        !entry.id.starts_with("agent-") && !matches!(entry.id, "zap-import" | "zap-import-update")
    })
}

#[test]
fn every_entry_has_a_name_of_its_own() {
    let ids: HashSet<&str> = ALL.iter().map(|entry| entry.id).collect();
    assert_eq!(ids.len(), ALL.len());
}

#[test]
fn every_entry_has_a_label_in_the_interface_language() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        app.read(|app| {
            for entry in settings_entries() {
                if (entry.state)(app) == State::Absent {
                    continue;
                }
                let label = (entry.label)(app);
                // A message that is missing comes back as its key.
                assert!(
                    !label.is_empty() && !label.starts_with("settings-"),
                    "{} is labelled {label:?}",
                    entry.id
                );
            }
        });
    });
}

#[test]
fn nothing_is_remembered_with_the_default_settings() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        app.read(|app| {
            for entry in settings_entries() {
                assert!(
                    !(entry.state)(app).is_kept(),
                    "{} is remembered by default",
                    entry.id
                );
            }
        });
    });
}

#[test]
fn a_silenced_question_is_listed_as_remembered_and_restoring_it_asks_again() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        let quit_warning = entry("quit-warning");
        GeneralSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .show_warning_before_quitting
                .set_value(false, ctx)
                .unwrap();
        });
        app.read(|app| assert_eq!((quit_warning.state)(app), State::Kept(None)));

        app.update(|app| (quit_warning.restore)(app));
        app.read(|app| {
            assert_eq!((quit_warning.state)(app), State::Open);
            assert!(*GeneralSettings::as_ref(app).show_warning_before_quitting);
        });
    });
}

#[test]
fn reconnecting_unasked_is_listed_as_remembered_and_restoring_it_asks_again() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        let reconnect = entry("ssh-reconnect");
        assert_eq!(reconnect.group, Group::Confirmations);
        app.read(|app| assert_eq!((reconnect.state)(app), State::Open));
        SshSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings.confirm_reconnect.set_value(false, ctx).unwrap();
        });
        app.read(|app| assert_eq!((reconnect.state)(app), State::Kept(None)));

        app.update(|app| (reconnect.restore)(app));
        app.read(|app| {
            assert_eq!((reconnect.state)(app), State::Open);
            assert!(*SshSettings::as_ref(app).confirm_reconnect);
        });
    });
}

#[test]
fn a_dismissed_banner_is_listed_as_remembered_and_restoring_it_shows_it_again() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        let banner = entry("vim-keybindings-banner");
        VimBannerSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .vim_keybindings_banner_state
                .set_value(BannerState::Dismissed, ctx)
                .unwrap();
        });
        app.read(|app| assert!((banner.state)(app).is_kept()));

        app.update(|app| (banner.restore)(app));
        app.read(|app| {
            assert_eq!(
                *VimBannerSettings::as_ref(app)
                    .vim_keybindings_banner_state
                    .value(),
                BannerState::NotDismissed
            );
        });
    });
}

#[test]
fn a_banner_silenced_in_the_private_store_is_restored_by_removing_its_key() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        let banner = entry("osc52-blocked-banner");
        let key = crate::terminal::view::OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY;
        app.read(|app| {
            assert_eq!((banner.state)(app), State::Open);
            app.private_user_preferences()
                .write_value(key, "true".to_owned())
                .unwrap();
            assert!((banner.state)(app).is_kept());
        });

        app.update(|app| (banner.restore)(app));
        app.read(|app| {
            assert_eq!(
                app.private_user_preferences().read_value(key).unwrap(),
                None
            );
            assert_eq!((banner.state)(app), State::Open);
        });
    });
}

#[test]
fn choices_made_host_by_host_say_for_how_many_hosts_and_are_all_forgotten() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        let by_host = entry("ssh-extension-by-host");
        SshSettings::handle(&app).update(&mut app, |settings, ctx| {
            let hosts = HashMap::from([
                ("me@one.example".to_owned(), "zap-ng".to_owned()),
                ("me@two.example".to_owned(), "none".to_owned()),
            ]);
            settings.extension_by_host.set_value(hosts, ctx).unwrap();
        });
        app.read(|app| match (by_host.state)(app) {
            State::Kept(Some(detail)) => assert!(detail.contains('2'), "{detail}"),
            state => panic!("{state:?}"),
        });

        app.update(|app| (by_host.restore)(app));
        app.read(|app| {
            assert!(
                SshSettings::as_ref(app)
                    .extension_by_host
                    .value()
                    .is_empty()
            );
        });
    });
}

#[test]
fn a_permission_given_for_good_is_withdrawn_by_restoring_it() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        let clipboard = entry("osc52-clipboard-access");
        TerminalSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .osc52_clipboard_access
                .set_value(Osc52ClipboardAccess::ReadWrite, ctx)
                .unwrap();
        });
        app.read(|app| assert!((clipboard.state)(app).is_kept()));

        app.update(|app| (clipboard.restore)(app));
        app.read(|app| {
            assert_eq!(
                *TerminalSettings::as_ref(app).osc52_clipboard_access.value(),
                Osc52ClipboardAccess::Deny
            );
        });
    });
}

#[test]
fn restoring_all_forgets_every_remembered_choice_and_counts_them() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        GeneralSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .show_warning_before_quitting
                .set_value(false, ctx)
                .unwrap();
            settings
                .open_in_warp_banner_dismissed_for_markdown
                .set_value(true, ctx)
                .unwrap();
        });
        LanguageSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings.show_restart_notice.set_value(false, ctx).unwrap();
        });
        ZapImportSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .synced_gist
                .set_value(ZapImportSyncedGist::Rename, ctx)
                .unwrap();
        });

        let restored = app.update(|app| restore_all(settings_entries(), app));
        assert_eq!(restored, 4);
        app.read(|app| {
            for entry in settings_entries() {
                assert!(!(entry.state)(app).is_kept(), "{} is still kept", entry.id);
            }
            assert!(*GeneralSettings::as_ref(app).show_warning_before_quitting);
            assert!(*LanguageSettings::as_ref(app).show_restart_notice);
        });
    });
}
