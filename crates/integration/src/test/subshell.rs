// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: added a test of Tab completions in a warpified subshell; renamed the Warp and Zap names to ZapNG.

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::time::Duration;

use settings::Setting as _;
use warp::integration_testing::input::{input_contains_string, tab_completions_menu_is_open};
use warp::integration_testing::step::new_step_with_default_assertions;
use warp::integration_testing::subshell::util::ssh_command;
use warp::integration_testing::subshell::{
    assert_subshell_banner_is_showing, assert_subshell_is_bootstrapped,
    enter_local_subshell_command, enter_remote_subshell_command, enter_ssh_password,
    set_auto_warpify_subshells, setup_gcloud_sdk, trigger_subshell_bootstrap,
    wait_for_password_prompt, warpify_subshell,
};
use warp::integration_testing::terminal::util::current_shell_starter_and_version;
use warp::integration_testing::terminal::{
    execute_command_successfully, wait_until_bootstrapped_single_pane_for_tab,
};
use warp::integration_testing::view_getters::{
    single_input_view_for_tab, single_terminal_view_for_tab,
};
use warp::root_view::SubshellCommandArg;
use warp::terminal::view::TerminalAction;
use warp::terminal::warpify::settings::AddedSubshellCommands;
use warp_terminal::shell::ShellType;
use warpui_core::integration::{AssertionOutcome, TestStep};
use warpui_core::windowing::WindowManager;
use warpui_core::windowing::state::ApplicationStage;
use warpui_core::{UpdateModel, async_assert};

use super::{Builder, new_builder};
use crate::util::skip_if_powershell_core_2303;

/// Generates an integration test that asserts that a local subshell of the given shell type can be
/// successfully bootstrapped.
macro_rules! generate_can_bootstrap_local_subshell_for_shell {
    ($fn_name:ident, $shell:literal) => {
        /// Ensure a local subshell bootstraps successfully.
        pub fn $fn_name() -> Builder {
            new_builder()
                // We've noticed that these tests sometimes fail due to not
                // cleaning up files after the test, so we use a temp dir
                // to hedge against this.
                .use_tmp_filesystem_for_test_root_directory()
                // TODO(CORE-2730): Re-enable once powershell has subshell support
                .set_should_run_test(skip_if_powershell_core_2303)
                .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
                .with_step(set_auto_warpify_subshells(false))
                .with_step(enter_local_subshell_command($shell))
                .with_step(assert_subshell_banner_is_showing())
                .with_step(trigger_subshell_bootstrap())
                .with_step(assert_subshell_is_bootstrapped(0, 0))
        }
    };
}

/// A local subshell started by a known command is Warpified without asking.
pub fn test_local_zsh_subshell_is_warpified_unasked() -> Builder {
    new_builder()
        .use_tmp_filesystem_for_test_root_directory()
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(enter_local_subshell_command("zsh"))
        .with_step(assert_subshell_is_bootstrapped(0, 0))
}

generate_can_bootstrap_local_subshell_for_shell!(test_can_bootstrap_local_bash_subshell, "bash");
generate_can_bootstrap_local_subshell_for_shell!(test_can_bootstrap_local_fish_subshell, "fish");
generate_can_bootstrap_local_subshell_for_shell!(test_can_bootstrap_local_zsh_subshell, "zsh");

/// In a warpified subshell, Tab after `cd ` opens the completions menu, as in the shell it was
/// started from, and inserts nothing into the input.
pub fn test_tab_opens_completions_in_warpified_subshell() -> Builder {
    new_builder()
        .use_tmp_filesystem_for_test_root_directory()
        .set_should_run_test(skip_if_powershell_core_2303)
        .with_setup(|utils| {
            let dir = utils.test_dir();
            std::fs::create_dir(dir.join("foo")).expect("must be able to create dirs for test");
        })
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(set_auto_warpify_subshells(false))
        .with_step(enter_local_subshell_command("bash").set_post_step_pause(Duration::from_secs(2)))
        .with_step(
            TestStep::new("Warpify the subshell").with_action(|app, window_id, _| {
                let terminal = single_terminal_view_for_tab(app, window_id, 0);
                app.dispatch_typed_action(
                    window_id,
                    &[terminal.id()],
                    &TerminalAction::TriggerSubshellBootstrap,
                );
            }),
        )
        .with_step(
            TestStep::new("Screenshot subshell-warpified")
                .set_post_step_pause(Duration::from_secs(3))
                .with_take_screenshot("subshell-warpified"),
        )
        .with_step(assert_subshell_is_bootstrapped(0, 0))
        .with_step(
            new_step_with_default_assertions("Type cd in the subshell's input")
                .with_typed_characters(&["cd "])
                .add_named_assertion("Input holds cd", input_contains_string(0, "cd ".into())),
        )
        .with_step(
            new_step_with_default_assertions("Press Tab")
                .with_keystrokes(&["tab"])
                .add_named_assertion(
                    "The completions menu is open",
                    tab_completions_menu_is_open(0, true),
                )
                .add_named_assertion(
                    "Tab inserted nothing",
                    input_contains_string(0, "cd ".into()),
                ),
        )
        .with_step(
            TestStep::new("Screenshot subshell-tab-completions")
                .with_take_screenshot("subshell-tab-completions"),
        )
}

/// Startup files of a shell that takes three seconds to start and another one for each prompt,
/// and loses what was typed before the prompt was there. A terminal does that to a long line,
/// of which it keeps the first 1024 bytes on macOS and 4096 on Linux; here it is all of it, so
/// that the test fails on both systems when something is typed too early.
///
/// They do so only once the marker file is there, for the subshell and not for the shell of the
/// tab.
const SLOW_STARTUP_FILES: [(&str, &str); 2] = [
    (
        ".zshrc",
        r#"
if [ -e ~/.slow_subshell ]; then
  sleep 3
  precmd() {
    [ -n "$WARP_IS_SUBSHELL" ] && return
    sleep 1
    while read -s -t 0.1 -k 1 _typed; do :; done
  }
fi
"#,
    ),
    (
        ".bashrc",
        r#"
if [ -e ~/.slow_subshell ]; then
  sleep 3
  lose_what_was_typed() {
    [ -n "$WARP_IS_SUBSHELL" ] && return
    sleep 1
    while read -r -s -t 0.1 -n 1 _typed; do :; done
  }
  PROMPT_COMMAND=lose_what_was_typed
fi
"#,
    ),
];

/// Generates an integration test that asserts that a local subshell of the given shell type is
/// warpified although its startup files and its prompt are slow.
macro_rules! generate_can_bootstrap_slow_local_subshell_for_shell {
    ($fn_name:ident, $shell:literal) => {
        /// Ensure a slow local subshell bootstraps successfully.
        pub fn $fn_name() -> Builder {
            new_builder()
                .use_tmp_filesystem_for_test_root_directory()
                .with_setup(|utils| {
                    for (file, contents) in SLOW_STARTUP_FILES {
                        let mut file = OpenOptions::new()
                            .append(true)
                            .create(true)
                            .open(utils.test_dir().join(file))
                            .expect("Should be able to open the startup file");
                        file.write_all(contents.as_bytes())
                            .expect("Should be able to write the startup file");
                    }
                })
                .set_should_run_test(skip_if_powershell_core_2303)
                .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
                .with_step(execute_command_successfully("touch ~/.slow_subshell"))
                .with_step(enter_local_subshell_command($shell))
                .with_step(warpify_subshell())
                .with_step(assert_subshell_is_bootstrapped(0, 0))
        }
    };
}

generate_can_bootstrap_slow_local_subshell_for_shell!(
    test_can_bootstrap_slow_local_bash_subshell,
    "bash"
);
generate_can_bootstrap_slow_local_subshell_for_shell!(
    test_can_bootstrap_slow_local_zsh_subshell,
    "zsh"
);

macro_rules! generate_can_bootstrap_remote_subshell_for_shell {
    ($fn_name:ident, $shell:literal) => {
        /// Ensure a local subshell bootstraps successfully.
        pub fn $fn_name() -> Builder {
            new_builder()
                // TODO(CORE-2333) PowerShell has no SSH wrapper.
                .set_should_run_test(|| {
                    let (starter, _) = current_shell_starter_and_version();
                    starter.shell_type() != ShellType::PowerShell
                })
                .with_user_defaults(HashMap::from([(
                    AddedSubshellCommands::storage_key().to_owned(),
                    serde_json::to_string(&vec![ssh_command($shell, false)])
                        .expect("Can serialize Vec<String> to string"),
                )]))
                .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
                .with_step(setup_gcloud_sdk())
                .with_step(enter_remote_subshell_command($shell))
                .with_step(wait_for_password_prompt(0 /*tab_idx*/, $shell))
                .with_step(
                    enter_ssh_password().set_post_step_pause(std::time::Duration::from_millis(250)),
                )
                .with_step(trigger_subshell_bootstrap())
                .with_step(assert_subshell_is_bootstrapped(0, 0))
        }
    };
}

generate_can_bootstrap_remote_subshell_for_shell!(test_can_bootstrap_remote_zsh_subshell, "zsh");
generate_can_bootstrap_remote_subshell_for_shell!(test_can_bootstrap_remote_bash_subshell, "bash");
// TODO(CORE-348): Consider upgrading the fish version in the testing VM so we can enable this
// test.
// generate_can_bootstrap_remote_subshell_for_shell!(test_can_bootstrap_remote_fish_subshell, "fish");

// Test the flow of creating a new window and running a command that should create a subshell and
//  automaticall bootstrapping AKA "warpifying" that subshell.
pub fn test_can_auto_bootstrap() -> Builder {
    const SUBSHELL_COMMAND: &str = "zsh";

    new_builder()
        // TODO(CORE-2730): Re-enable once powershell has subshell support
        .set_should_run_test(skip_if_powershell_core_2303)
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(TestStep::new("foo").add_assertion(|app, window_id| {
            app.update_model(
                &app.get_singleton_model_handle::<WindowManager>(),
                |window_manager, _| {
                    window_manager.overwrite_for_test(ApplicationStage::Active, Some(window_id));
                    AssertionOutcome::Success
                },
            )
        }))
        .with_step(
            new_step_with_default_assertions("Insert subshell command in new tab").with_action(
                move |app, _, _| {
                    app.dispatch_global_action(
                        "root_view:open_new_tab_insert_subshell_command_and_bootstrap_if_supported",
                        SubshellCommandArg {
                            command: SUBSHELL_COMMAND.to_owned(),
                            shell_type: Some(ShellType::Zsh),
                        },
                    );
                },
            ),
        )
        .with_step(wait_until_bootstrapped_single_pane_for_tab(1))
        .with_step(
            new_step_with_default_assertions("Check that subshell command was inserted")
                .add_named_assertion(
                    "Check that input buffer contains the subshell command",
                    |app, window_id| {
                        let input_view = single_input_view_for_tab(app, window_id, 1);
                        input_view.read(app, |input, ctx| {
                            async_assert!(
                                input.buffer_text(ctx) == SUBSHELL_COMMAND,
                                "Subshell command was not inserted"
                            )
                        })
                    },
                ),
        )
        .with_step(
            new_step_with_default_assertions("run subshell command").with_keystrokes(&["enter"]),
        )
        .with_step(assert_subshell_is_bootstrapped(1, 0))
}
