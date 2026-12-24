// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::HashSet;
use std::path::PathBuf;

use warpui::App;

use super::*;
use crate::test_util::settings::initialize_settings_for_tests;

fn entry(id: &str) -> &'static RememberedChoice {
    ALL.iter()
        .find(|entry| entry.id == id)
        .unwrap_or_else(|| panic!("no entry {id}"))
}

fn write_private_flag(key: &str, app: &AppContext) {
    app.private_user_preferences()
        .write_value(key, "true".to_owned())
        .unwrap();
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
fn a_blocked_clipboard_access_is_silenced_by_two_things_and_restoring_takes_both_back() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        let clipboard = entry("osc52-clipboard-access");
        app.read(|app| {
            assert_eq!((clipboard.state)(app), State::Open);
            // Denied, and the banner that asks about it closed for good.
            write_private_flag(OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY, app);
            assert!((clipboard.state)(app).is_kept());
        });

        // Always allowed on top of it: restoring only that would leave nothing that asks.
        TerminalSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .osc52_clipboard_access
                .set_value(Osc52ClipboardAccess::WriteOnly, ctx)
                .unwrap();
        });
        app.update(|app| (clipboard.restore)(app));
        app.read(|app| {
            assert!(!private_flag_is_set(
                OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY,
                app
            ));
            assert_eq!((clipboard.state)(app), State::Open);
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

fn remember_extension(host: &str, choice: SshExtensionChoice, app: &mut App) {
    SshSettings::handle(app).update(app, |settings, ctx| {
        settings.remember_extension_choice(host, Some(choice), ctx);
    });
}

#[test]
fn a_host_is_forgotten_alone_and_the_others_stay() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        remember_extension("me@one.example", SshExtensionChoice::ZapNg, &mut app);
        remember_extension("me@two.example", SshExtensionChoice::None, &mut app);
        let per_host = entry("ssh-extension-by-host").per_host.as_ref().unwrap();

        app.update(|app| {
            let lines = (per_host.lines)(app);
            assert_eq!(names(&lines), ["me@one.example", "me@two.example"]);
            assert_ne!(lines[0].choice, lines[1].choice);
            per_host.restore(&lines[0], app);
            assert_eq!(names(&(per_host.lines)(app)), ["me@two.example"]);
        });
    });
}

fn names(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|line| line.name.as_str()).collect()
}

#[test]
fn what_silences_the_ssh_extension_for_every_host_is_listed_and_restored_with_the_hosts() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        remember_extension("me@one.example", SshExtensionChoice::ZapNg, &mut app);
        WarpifySettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .ssh_extension_install_mode
                .set_value(SshExtensionInstallMode::NeverInstall, ctx)
                .unwrap();
        });
        SshSettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .prefer_official_extension
                .set_value(true, ctx)
                .unwrap();
        });
        let extension = entry("ssh-extension-by-host");
        let per_host = extension.per_host.as_ref().unwrap();

        app.update(|app| {
            // A host forgotten alone still falls under the general setting, which stays listed.
            let lines = (per_host.lines)(app);
            assert_eq!(lines.len(), 3);
            per_host.restore(&lines[0], app);
            assert_eq!((per_host.lines)(app).len(), 2);
            assert_eq!(
                (extension.state)(app),
                State::Kept(Some(SshExtensionInstallMode::NeverInstall.display_name()))
            );

            (extension.restore)(app);
            assert_eq!((extension.state)(app), State::Open);
            assert_eq!(
                *WarpifySettings::as_ref(app)
                    .ssh_extension_install_mode
                    .value(),
                SshExtensionInstallMode::AlwaysAsk
            );
            assert!(!*SshSettings::as_ref(app).prefer_official_extension);
        });
    });
}

#[test]
fn a_plugin_hint_names_the_agent_and_the_host_and_is_restored_for_that_pair_alone() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        AISettings::handle(&app).update(&mut app, |settings, ctx| {
            let versions = HashMap::from([
                ("claude@me@one.example".to_owned(), "1.2.0".to_owned()),
                ("codex@me@one.example".to_owned(), "1.2.0".to_owned()),
                ("claude".to_owned(), "1.3.0".to_owned()),
            ]);
            settings
                .plugin_update_chip_dismissed_for_version_map
                .set_value(versions, ctx)
                .unwrap();
        });
        let update = entry("cli-agent-plugin-update");
        let per_host = update.per_host.as_ref().unwrap();

        app.update(|app| {
            let lines = (per_host.lines)(app);
            let agents: Vec<&str> = lines
                .iter()
                .map(|line| line.agent.as_ref().unwrap().1.as_str())
                .collect();
            assert_eq!(
                agents,
                [
                    CLIAgent::Claude.display_name(),
                    CLIAgent::Claude.display_name(),
                    CLIAgent::Codex.display_name()
                ]
            );
            // This computer first, then the hosts.
            assert_eq!(names(&lines)[1..], ["me@one.example", "me@one.example"]);
            assert_eq!(lines[0].choice.as_deref(), Some("1.3.0"));
            // One host and this computer, whatever the number of agents.
            match (update.state)(app) {
                State::Kept(Some(detail)) => assert!(detail.contains('2'), "{detail}"),
                state => panic!("{state:?}"),
            }

            per_host.restore(&lines[1], app);
            let mut left: Vec<String> = AISettings::as_ref(app)
                .plugin_update_chip_dismissed_for_version_map
                .value()
                .keys()
                .cloned()
                .collect();
            left.sort();
            assert_eq!(left, ["claude", "codex@me@one.example"]);
        });
    });
}

/// Sets a field of a settings group.
macro_rules! set {
    ($app:expr, $settings:ty, $field:ident, $value:expr) => {
        <$settings>::handle($app).update($app, |settings, ctx| {
            settings.$field.set_value($value, ctx).unwrap();
        })
    };
}

/// Silences the entry `id` the way the user does it where the thing itself appears.
fn silence(id: &str, app: &mut AppContext) {
    let profiles = AIExecutionProfilesModel::handle(app);
    let profile = profiles.as_ref(app).default_profile_id();
    match id {
        "quit-warning" => set!(app, GeneralSettings, show_warning_before_quitting, false),
        "quick-tab-close" => set!(app, TabSettings, confirm_quick_tab_close, false),
        "ssh-reconnect" => set!(app, SshSettings, confirm_reconnect, false),
        "ssh-disconnect" => set!(app, SshSettings, confirm_disconnect, false),
        "zap-import-synced-gist" => {
            set!(
                app,
                ZapImportSettings,
                synced_gist,
                ZapImportSyncedGist::Copy
            )
        }
        "language-restart-notice" => set!(app, LanguageSettings, show_restart_notice, false),
        "osc52-clipboard-access" => write_private_flag(OSC52_CLIPBOARD_BANNER_SUPPRESSED_KEY, app),
        "agent-read-files" => profiles.update(app, |model, ctx| {
            model.set_read_files(&profile, &ActionPermission::AlwaysAllow, ctx)
        }),
        "agent-write-to-commands" => profiles.update(app, |model, ctx| {
            model.set_write_to_pty(&profile, &WriteToPtyPermission::AlwaysAllow, ctx)
        }),
        "agent-ask-questions" => profiles.update(app, |model, ctx| {
            model.set_ask_user_question(&profile, AskUserQuestionPermission::Never, ctx)
        }),
        "aws-bedrock-auto-login" => set!(app, AISettings, aws_bedrock_auto_login, true),
        "ssh-extension-by-host" => SshSettings::handle(app).update(app, |settings, ctx| {
            settings.remember_extension_choice(
                "me@one.example",
                Some(SshExtensionChoice::None),
                ctx,
            )
        }),
        "cli-agent-plugin-install" => set!(
            app,
            AISettings,
            plugin_install_chip_dismissed_map,
            HashMap::from([("claude".to_owned(), true)])
        ),
        "cli-agent-plugin-update" => set!(
            app,
            AISettings,
            plugin_update_chip_dismissed_for_version_map,
            HashMap::from([("claude".to_owned(), "1.0.0".to_owned())])
        ),
        "terminal-help-block" => {
            set!(app, TerminalSettings, show_terminal_zero_state_block, false)
        }
        "agent-shortcut-hints" => set!(app, InputSettings, show_agent_zero_state_hints, false),
        "use-agent-footer" => set!(
            app,
            AISettings,
            should_render_use_agent_footer_for_user_commands,
            false
        ),
        "suggested-rules" => set!(app, AISettings, rule_suggestions_enabled_internal, false),
        "suggested-code-banners" => {
            set!(app, AISettings, code_suggestions_enabled_internal, false)
        }
        "ssh-completions-banner" => write_private_flag(CONTROL_MASTER_BANNER_SUPPRESSED_KEY, app),
        "default-shell-banner" => set!(
            app,
            GeneralSettings,
            user_default_shell_unsupported_banner_state,
            BannerState::Dismissed
        ),
        "vim-keybindings-banner" => set!(
            app,
            VimBannerSettings,
            vim_keybindings_banner_state,
            BannerState::Dismissed
        ),
        "emacs-bindings-banner" => set!(
            app,
            EmacsBindingsSettings,
            emacs_bindings_banner_state,
            BannerState::Dismissed
        ),
        "open-markdown-banner" => set!(
            app,
            GeneralSettings,
            open_in_warp_banner_dismissed_for_markdown,
            true
        ),
        "open-code-banner" => set!(
            app,
            GeneralSettings,
            open_in_warp_banner_dismissed_for_code_and_text,
            true
        ),
        "aws-bedrock-login-banner" => {
            set!(app, AISettings, aws_bedrock_login_banner_dismissed, true)
        }
        "permission-setup" => write_private_flag("ZapNGPermissionSetupCompleted", app),
        _ => panic!("say here how the user silences {id}"),
    }
}

#[test]
fn every_entry_silenced_by_the_user_is_open_again_once_restored() {
    App::test((), |mut app| async move {
        crate::workspace::view::tests::initialize_app(&mut app);
        for entry in ALL {
            // The import plugin's questions are kept in the `zap-ng.toml` of whoever runs the
            // tests.
            if matches!(entry.id, "zap-import" | "zap-import-update")
                || app.read(|app| (entry.state)(app) == State::Absent)
            {
                continue;
            }
            // Each step in an update of its own: the profiles follow the settings by an event.
            app.update(|app| (entry.restore)(app));
            app.read(|app| assert_eq!((entry.state)(app), State::Open, "{}", entry.id));
            app.update(|app| silence(entry.id, app));
            app.read(|app| assert!((entry.state)(app).is_kept(), "{}", entry.id));
            app.update(|app| (entry.restore)(app));
            app.read(|app| assert_eq!((entry.state)(app), State::Open, "{}", entry.id));
        }
    });
}

#[test]
fn the_tutorials_start_over_and_leave_the_users_own_settings_alone() {
    App::test((), |mut app| async move {
        crate::workspace::view::tests::initialize_app(&mut app);
        app.update(|app| {
            write_private_flag(ALIAS_EXPANSION_BANNER_SEEN_KEY, app);
            set!(
                app,
                AISettings,
                agent_mode_setup_banner_shown_for_repo_paths,
                vec![PathBuf::from("/tmp/repository")]
            );
            set!(
                app,
                AISettings,
                dismissed_voice_input_new_feature_popup,
                true
            );
            set!(app, AISettings, entered_agent_mode_num_times, 100);
            set!(app, AISettings, explicitly_interacted_with_voice, true);
            set!(
                app,
                CodeSettings,
                dismissed_code_toolbelt_new_feature_popup,
                true
            );
            set!(
                app,
                GeneralSettings,
                welcome_tips_skipped_or_completed,
                true
            );
            set!(
                app,
                SessionSettings,
                notifications,
                NotificationsSettings {
                    mode: NotificationsMode::Dismissed,
                    ..Default::default()
                }
            );
            // Not a tutorial: something the user turned off.
            set!(app, GeneralSettings, show_warning_before_quitting, false);

            reset_tutorials(app);

            assert!(!private_flag_is_set(ALIAS_EXPANSION_BANNER_SEEN_KEY, app));
            let ai = AISettings::as_ref(app);
            assert!(
                ai.agent_mode_setup_banner_shown_for_repo_paths
                    .value()
                    .is_empty()
            );
            assert!(!*ai.dismissed_voice_input_new_feature_popup);
            assert_eq!(*ai.entered_agent_mode_num_times, 0);
            assert!(!*ai.explicitly_interacted_with_voice);
            assert!(!*CodeSettings::as_ref(app).dismissed_code_toolbelt_new_feature_popup);
            assert!(!*GeneralSettings::as_ref(app).welcome_tips_skipped_or_completed);
            assert_eq!(
                SessionSettings::as_ref(app).notifications.mode,
                NotificationsMode::Unset
            );
            assert!(!*GeneralSettings::as_ref(app).show_warning_before_quitting);
        });
    });
}

#[test]
fn starting_the_tutorials_over_does_not_touch_notifications_that_are_on_or_off() {
    App::test((), |mut app| async move {
        crate::workspace::view::tests::initialize_app(&mut app);
        for mode in [NotificationsMode::Enabled, NotificationsMode::Disabled] {
            app.update(|app| {
                set!(
                    app,
                    SessionSettings,
                    notifications,
                    NotificationsSettings {
                        mode,
                        ..Default::default()
                    }
                );
                reset_tutorials(app);
                assert_eq!(SessionSettings::as_ref(app).notifications.mode, mode);
            });
        }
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
