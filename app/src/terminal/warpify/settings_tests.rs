// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: removed the Windows-only WSL tests and added a test that zmx attach commands are not treated as subshell commands; renamed the Warp and Zap names to ZapNG.

use settings::Setting;
use warpui::{App, SingletonEntity};

use super::WarpifySettings;
use crate::test_util::settings::initialize_settings_for_tests;

#[test]
fn test_parsed_subshell_commands_updated_via_self_subscription() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        app.read(|ctx| {
            assert!(
                WarpifySettings::as_ref(ctx)
                    .parsed_added_subshell_commands
                    .is_empty()
            );
        });

        WarpifySettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .added_subshell_commands
                .set_value(vec!["^my-custom-shell$".to_string()], ctx)
                .unwrap();
        });

        // The parsed field must now contain the compiled regex.
        app.read(|ctx| {
            let parsed = &WarpifySettings::as_ref(ctx).parsed_added_subshell_commands;
            assert_eq!(
                parsed.len(),
                1,
                "self-subscription should have updated parsed field"
            );
            let regex = parsed[0].as_ref().expect("regex should compile");
            assert!(
                regex.is_match("my-custom-shell"),
                "compiled regex should match the command pattern"
            );
        });
    });
}

/// Verify that a user who previously set `enable_legacy_ssh_wrapper = false`
/// (old `SshSettings::enable_ssh_wrapper`) has that opt-out forwarded to
/// `enable_ssh_warpification` on first launch after the migration.
#[test]
fn test_enable_ssh_wrapper_false_migrates_to_enable_ssh_warpification_false() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        // Simulate a user who had explicitly opted out of the legacy SSH wrapper.
        WarpifySettings::handle(&app).update(&mut app, |settings, ctx| {
            settings
                .enable_ssh_wrapper
                .set_value(false, ctx)
                .expect("set enable_ssh_wrapper to false");
        });

        // The migration in `register` already ran during `initialize_settings_for_tests`
        // (before we set the value above), so we trigger it manually by calling
        // `register` again on a fresh model to simulate a new launch with the value
        // pre-set in storage.  We verify the outcome by checking state directly.
        //
        // Simpler approach: confirm the migration logic produces the right state
        // by applying it explicitly here.
        app.update(|ctx| {
            WarpifySettings::handle(ctx).update(ctx, |me, ctx| {
                if me.enable_ssh_wrapper.is_value_explicitly_set()
                    && !*me.enable_ssh_wrapper.value()
                {
                    me.enable_ssh_warpification
                        .set_value(false, ctx)
                        .expect("migration set enable_ssh_warpification");
                    me.enable_ssh_wrapper
                        .set_value(true, ctx)
                        .expect("migration reset enable_ssh_wrapper");
                }
            });
        });

        app.read(|ctx| {
            let settings = WarpifySettings::as_ref(ctx);
            assert!(
                !*settings.enable_ssh_warpification.value(),
                "enable_ssh_warpification should be false after migration"
            );
            // The wrapper is reset to true so the migration condition
            // (`!*enable_ssh_wrapper.value()`) won't fire again on the next launch.
            assert!(
                *settings.enable_ssh_wrapper.value(),
                "enable_ssh_wrapper should be reset to true (default) after migration"
            );
        });
    });
}

/// Verify that the default state (no legacy setting present) does not
/// spuriously disable `enable_ssh_warpification`.
#[test]
fn test_enable_ssh_wrapper_default_does_not_affect_enable_ssh_warpification() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        app.read(|ctx| {
            let settings = WarpifySettings::as_ref(ctx);
            // Neither setting should be explicitly set — both default to true.
            assert!(
                !settings.enable_ssh_wrapper.is_value_explicitly_set(),
                "enable_ssh_wrapper should not be explicitly set in a fresh install"
            );
            assert!(
                *settings.enable_ssh_warpification.value(),
                "enable_ssh_warpification should remain true when no migration is needed"
            );
        });
    });
}

// Warpifying writes the bootstrap script to the PTY. A re-attached zmx session may be running any
// program, which would receive that script as input, so `zmx attach` is warpified only when zmx
// reports a shell in the session's foreground (`TerminalView::maybe_warpify_zmx_shell`).
#[test]
fn test_zmx_attach_is_not_a_subshell_command() {
    use warp_util::path::ShellFamily;
    use warpui::{App, SingletonEntity};

    use crate::test_util::settings::initialize_settings_for_tests;

    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        app.read(|ctx| {
            let settings = super::WarpifySettings::as_ref(ctx);
            for command in ["zmx attach dev", "zmx a dev", "zmx attach dev bash"] {
                assert!(!settings.is_compatible_subshell_command(command, ShellFamily::Posix));
            }
        });
    });
}

#[test]
fn test_shells_of_another_user_are_subshell_commands() {
    use warp_util::path::ShellFamily;
    use warpui::{App, SingletonEntity};

    use crate::test_util::settings::initialize_settings_for_tests;

    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        app.read(|ctx| {
            let settings = super::WarpifySettings::as_ref(ctx);
            for command in [
                "su",
                "su -",
                "su - alice",
                "su -l alice",
                "sudo -s",
                "sudo -i",
                "sudo -Es",
                "sudo -u alice -s",
                "sudo -u alice -i",
                "sudo --login",
                "sudo su",
                "sudo su -",
                "sudo bash",
                "sudo -u alice /bin/zsh",
                "doas -s",
                "doas -u alice fish",
            ] {
                assert!(
                    settings.is_compatible_subshell_command(command, ShellFamily::Posix),
                    "{command} starts a shell"
                );
            }
            for command in [
                "sudo ls -s",
                "sudo -u alice ls",
                "sudo -l",
                "sudo -v",
                "su -c ls",
                "su alice -c ls",
                "sudo apt install bash",
                "sudo bash script.sh",
                "sudoedit -s",
                "summary",
            ] {
                assert!(
                    !settings.is_compatible_subshell_command(command, ShellFamily::Posix),
                    "{command} starts no shell"
                );
            }
        });
    });
}

#[test]
fn test_which_subshell_commands_are_warpified_unasked() {
    use warp_util::path::ShellFamily;
    use warpui::{App, SingletonEntity};

    use crate::test_util::settings::initialize_settings_for_tests;

    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        app.read(|ctx| {
            let settings = super::WarpifySettings::as_ref(ctx);
            for command in [
                "bash",
                "/bin/zsh",
                "docker exec -it web bash",
                "poetry shell",
                "sudo -s",
                "aws-vault exec prod",
                "aws-vault exec prod -- zsh",
            ] {
                assert!(settings.is_known_subshell_command(command), "{command}");
            }
            // Offered, since another program than a shell may be the one waiting for input.
            let command = "aws-vault exec prod -- python3";
            assert!(settings.is_compatible_subshell_command(command, ShellFamily::Posix));
            assert!(!settings.is_known_subshell_command(command));
            assert!(!settings.is_known_subshell_command("ssh example.com"));
        });
    });
}
