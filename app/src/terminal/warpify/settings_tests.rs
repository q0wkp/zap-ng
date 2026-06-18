// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed the Windows-only WSL tests and added a test that zmx attach commands are not treated as subshell commands; renamed the Warp and Zap names to ZapNG.

use settings::Setting;
use warpui::{App, SingletonEntity};

use super::WarpifySettings;
use crate::test_util::settings::initialize_settings_for_tests;

#[test]
fn test_parsed_subshell_commands_updated_via_self_subscription() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);

        app.read(|ctx| {
            assert!(WarpifySettings::as_ref(ctx)
                .parsed_added_subshell_commands
                .is_empty());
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

// ZapNGifying writes the bootstrap script to the PTY. A re-attached zmx session may be running any
// program, which would receive that script as input.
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
