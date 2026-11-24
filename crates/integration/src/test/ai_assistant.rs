// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use zap_ng::integration_testing::step::new_step_with_default_assertions;
use zap_ng::integration_testing::terminal::util::ExpectedExitStatus;
use zap_ng::integration_testing::terminal::{
    assert_selected_block_index_is_last_renderable, execute_command_for_single_terminal_in_tab,
    wait_until_bootstrapped_single_pane_for_tab,
};
use zap_ng::integration_testing::view_getters::ai_assistant_panel_view;
use zap_ng_ui::async_assert;

use super::new_builder;
use crate::Builder;

/// Checks if the Ask ZapNG AI keybinding works correctly when a block is selected.
/// This is a regression test: https://linear.app/warpdotdev/issue/WAR-6758/warp-ai-ask-from-block-keybinding-doesnt-work-as-expected.
pub fn test_ask_zap_ng_ai_keybinding_for_selected_block() -> Builder {
    new_builder()
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(execute_command_for_single_terminal_in_tab(
            0,
            String::from("echo foo"),
            ExpectedExitStatus::Success,
            "foo",
        ))
        .with_step(
            new_step_with_default_assertions("select block")
                .with_keystrokes(&["cmdorctrl-up"])
                .add_named_assertion(
                    "ensure block is selected",
                    assert_selected_block_index_is_last_renderable(),
                ),
        )
        .with_step(
            new_step_with_default_assertions("select block")
                .with_keystrokes(&["ctrl-shift-space"])
                .add_named_assertion("ask warp ai from selected block", |app, window_id| {
                    let ai_assistant_panel = ai_assistant_panel_view(app, window_id);
                    ai_assistant_panel.read(app, |view, ctx| {
                        let expected_code_block = "```warp\nfoo\n```";
                        let editor_content = view.editor().as_ref(ctx).buffer_text(ctx);
                        async_assert!(editor_content.contains(expected_code_block))
                    })
                }),
        )
}
