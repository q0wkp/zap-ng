// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use warp::integration_testing::step::new_step_with_default_assertions;
use warp::integration_testing::terminal::util::ExpectedExitStatus;
use warp::integration_testing::terminal::{
    clear_blocklist_to_remove_bootstrapped_blocks, execute_command_for_single_terminal_in_tab,
    wait_until_bootstrapped_single_pane_for_tab,
};
use warp::integration_testing::view_getters::single_terminal_view_for_tab;
use warpui_core::async_assert_eq;
use warpui_core::integration::TestStep;

use crate::Builder;
use crate::util::{ShellRcType, write_rc_files_for_test};

/// A command that starts with an alias shows its expansion under it, in the input while it is
/// typed and in its block once it ran, while the command itself stays as typed. Takes
/// screenshots of both (`typed.png`, `ran.png`) for a look at the drawing.
pub fn test_alias_preview() -> Builder {
    Builder::new()
        .with_real_display()
        .with_setup(|utils| {
            write_rc_files_for_test(
                utils.test_dir(),
                "alias ll='ls -alF'\n",
                [ShellRcType::Bash, ShellRcType::Zsh],
            );
        })
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(clear_blocklist_to_remove_bootstrapped_blocks())
        .with_step(TestStep::new("Type an alias").with_input_string("ll", None))
        .with_step(TestStep::new("Screenshot of the input").with_take_screenshot("typed.png"))
        .with_step(TestStep::new("Clear the input").with_keystrokes(&["ctrl-u"]))
        .with_step(execute_command_for_single_terminal_in_tab(
            0,
            "ll -d /".to_owned(),
            ExpectedExitStatus::Success,
            (),
        ))
        .with_step(
            new_step_with_default_assertions("The block keeps the expansion")
                .add_assertion(|app, window_id| {
                    let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
                    let (command, preview) = terminal_view.read(app, |view, _| {
                        let model = view.model.lock();
                        let block = model
                            .block_list()
                            .last_non_hidden_block()
                            .expect("Must have visible blocks.");
                        (
                            block.command_to_string(),
                            block.alias_preview().map(str::to_owned),
                        )
                    });
                    async_assert_eq!(
                        (command.trim().to_owned(), preview),
                        ("ll -d /".to_owned(), Some("ls -alF -d /".to_owned()))
                    )
                })
                .with_take_screenshot("ran.png"),
        )
}
