// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Tab bound to both accepting autosuggestions and opening completions, in a real session with
//! a real shell. Tab goes down and up as a keyboard sends it: on macOS through the window and
//! its host view as native events, so that the platform's conversion of presses, releases and
//! repeats takes part; elsewhere as the app's own key events.
//!
//! The candidates are files the test puts in its home, where the shell starts: `ls tabfix_`
//! has two, `ls tabfix_al` one, and `ls zzqq` none.

use std::time::Duration;

use settings::Setting as _;
use warp::integration_testing::input::{
    AutosuggestionState, assert_autosuggestion_state, input_contains_string,
    open_cli_agent_rich_input, tab_completions_menu_is_open,
};
use warp::integration_testing::ssh_profiles::start_in_english;
use warp::integration_testing::step::new_step_with_default_assertions;
use warp::integration_testing::terminal::wait_until_bootstrapped_single_pane_for_tab;
use warp::integration_testing::view_getters::{
    single_input_suggestions_view_for_tab, single_input_view_for_tab,
};
use warp::settings::InputSettings;
use warp_features::FeatureFlag;
use warpui_core::integration::{AssertionCallback, TestStep};
use warpui_core::keymap::{Keystroke, Trigger};
use warpui_core::{SingletonEntity, async_assert, async_assert_eq};

use super::new_builder;
use crate::Builder;
use crate::util::{ShellRcType, write_rc_files_for_test};

/// The two candidates of `ls tabfix_`, in the order the completion engine gives them.
const FIRST: &str = "tabfix_alpha.txt";
const SECOND: &str = "tabfix_beta.txt";

/// Longer than the default long-press time, 300 ms.
const LONG_PRESS: Duration = Duration::from_millis(500);

/// A builder whose shell starts in a home holding the candidates, with Tab bound to both
/// accepting autosuggestions and opening completions.
fn merged_tab_builder() -> Builder {
    start_in_english();
    new_builder()
        .with_setup(|utils| {
            let dir = utils.test_dir();
            write_rc_files_for_test(
                &dir,
                "cd -- \"$HOME\"",
                [ShellRcType::Zsh, ShellRcType::Bash, ShellRcType::Fish],
            );
            for file in [FIRST, SECOND] {
                std::fs::write(dir.join(file), "").expect("should create a candidate file");
            }
        })
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(
            TestStep::new("Bind Tab to both accepting autosuggestions and completing")
                .with_action(|app, _, _| {
                    app.update(|ctx| {
                        for name in [
                            "editor_view:insert_autosuggestion",
                            "input:open_completion_suggestions",
                        ] {
                            ctx.set_custom_trigger(
                                name.to_owned(),
                                Trigger::Keystrokes(vec![Keystroke::parse("tab").unwrap()]),
                            );
                        }
                    });
                })
                .add_assertion(|app, _| {
                    app.read(|ctx| {
                        async_assert!(
                            warp::terminal::input::is_tab_for_autosuggestions_and_completions(ctx)
                        )
                    })
                }),
        )
}

/// Types `text` and waits until the gray text `gray` is shown, with `more` other candidates.
fn type_and_wait_for_gray(text: &str, gray: &str, more: Option<usize>) -> TestStep {
    new_step_with_default_assertions(&format!("Type {text:?}"))
        .with_typed_characters(&[text])
        .set_timeout(Duration::from_secs(20))
        .add_named_assertion("the input", input_contains_string(0, text.to_owned()))
        .add_named_assertion(
            "the gray text",
            assert_autosuggestion_state(0, AutosuggestionState::ActiveWithText(gray.to_owned())),
        )
        .add_named_assertion("the count of the others", more_candidates(more))
}

fn more_candidates(expected: Option<usize>) -> AssertionCallback {
    Box::new(move |app, window_id| {
        let input = single_input_view_for_tab(app, window_id, 0);
        input.read(app, |input, ctx| {
            async_assert_eq!(input.editor().as_ref(ctx).more_candidates(), expected)
        })
    })
}

/// The menu's rows and the row selected.
fn menu_rows(rows: &'static [&'static str], selected: usize) -> AssertionCallback {
    Box::new(move |app, window_id| {
        let suggestions = single_input_suggestions_view_for_tab(app, window_id, 0);
        suggestions.read(app, |view, _| {
            let texts: Vec<_> = view.items().iter().map(|item| item.text()).collect();
            async_assert!(
                texts == rows && view.selected_index() == Some(selected),
                "expected rows {rows:?} with {selected} selected, got {texts:?} with {:?}",
                view.selected_index()
            )
        })
    })
}

/// The single row of text the menu shows when it has no candidates.
fn menu_text(expected: &'static str) -> AssertionCallback {
    Box::new(move |app, window_id| {
        let suggestions = single_input_suggestions_view_for_tab(app, window_id, 0);
        suggestions.read(app, |view, _| {
            async_assert_eq!(view.empty_text(), Some(expected))
        })
    })
}

fn clear_input(name: &str) -> TestStep {
    new_step_with_default_assertions(name)
        .with_action(|app, window_id, _| {
            let input = single_input_view_for_tab(app, window_id, 0);
            input.update(app, |input, ctx| {
                input.clear_buffer_and_reset_undo_stack(ctx)
            });
        })
        .add_assertion(input_contains_string(0, String::new()))
}

fn set_long_press(millis: u64) -> TestStep {
    TestStep::new(&format!("Set the long-press time to {millis} ms")).with_action(
        move |app, _, _| {
            InputSettings::handle(app).update(app, |settings, ctx| {
                settings
                    .tab_long_press_ms
                    .set_value(millis, ctx)
                    .expect("should set the long-press time");
            });
        },
    )
}

/// The gray text with its count; a short press takes it with a space; held past the long-press
/// time, Tab opens the menu with the first row selected, and the next Tab accepts that row;
/// repeats while Tab is held do nothing more.
pub fn test_merged_tab_short_and_long_press() -> Builder {
    merged_tab_builder()
        .with_step(type_and_wait_for_gray("ls tabfix_", "alpha.txt", Some(1)))
        .with_step(
            new_step_with_default_assertions("A short press takes the gray text")
                .with_key_press("tab")
                .add_assertion(input_contains_string(0, format!("ls {FIRST} "))),
        )
        .with_step(clear_input("Clear the input"))
        .with_step(type_and_wait_for_gray("ls tabfix_", "alpha.txt", Some(1)))
        .with_step(
            new_step_with_default_assertions("A long press opens the menu")
                .with_key_held("tab", LONG_PRESS)
                .add_named_assertion("the menu is open", tab_completions_menu_is_open(0, true))
                .add_named_assertion("the rows", menu_rows(&[FIRST, SECOND], 0))
                .add_named_assertion(
                    "the input is unchanged",
                    input_contains_string(0, "ls tabfix_".to_owned()),
                ),
        )
        .with_step(
            new_step_with_default_assertions("Tab in the menu accepts the selected row")
                .with_key_press("tab")
                .add_named_assertion("the menu is closed", tab_completions_menu_is_open(0, false))
                .add_assertion(input_contains_string(0, format!("ls {FIRST} "))),
        )
        .with_step(clear_input("Clear the input again"))
        .with_step(type_and_wait_for_gray("ls tabfix_", "alpha.txt", Some(1)))
        .with_step(
            new_step_with_default_assertions("Repeats while Tab is held do nothing more")
                .with_key_down("tab")
                .with_pause(LONG_PRESS)
                .with_key_repeat("tab")
                .with_pause(Duration::from_millis(50))
                .with_key_repeat("tab")
                .with_pause(Duration::from_millis(50))
                .with_key_repeat("tab")
                .with_key_up("tab")
                .add_named_assertion("the menu is open", tab_completions_menu_is_open(0, true))
                .add_named_assertion("the first row is selected", menu_rows(&[FIRST, SECOND], 0))
                .add_named_assertion(
                    "the input is unchanged",
                    input_contains_string(0, "ls tabfix_".to_owned()),
                ),
        )
}

/// A single candidate is taken as Tab goes down; with none, a command is left as it is and a
/// message to the agent (here one to a CLI agent, written in the rich input) is indented by four
/// spaces.
pub fn test_merged_tab_single_and_no_candidates() -> Builder {
    FeatureFlag::CLIAgentRichInput.set_enabled(true);
    merged_tab_builder()
        .with_step(type_and_wait_for_gray("ls tabfix_al", "pha.txt", None))
        .with_step(
            new_step_with_default_assertions("A single candidate is taken as Tab goes down")
                .with_key_down("tab")
                .add_assertion(input_contains_string(0, format!("ls {FIRST} "))),
        )
        .with_step(
            new_step_with_default_assertions("Releasing Tab changes nothing")
                .with_key_up("tab")
                .add_assertion(input_contains_string(0, format!("ls {FIRST} "))),
        )
        .with_step(clear_input("Clear the input"))
        .with_step(
            new_step_with_default_assertions("Type a word with no candidates")
                .with_typed_characters(&["ls zzqq"])
                // The candidates are computed meanwhile.
                .with_pause(Duration::from_secs(1))
                .with_key_press("tab")
                .with_pause(Duration::from_secs(1))
                .add_named_assertion(
                    "the command is unchanged",
                    input_contains_string(0, "ls zzqq".to_owned()),
                )
                .add_named_assertion("no menu", tab_completions_menu_is_open(0, false)),
        )
        .with_step(clear_input("Clear the input again"))
        .with_step(open_cli_agent_rich_input(0))
        .with_step(
            new_step_with_default_assertions("The input takes a message to the agent")
                .add_named_assertion(
                    "the input is empty",
                    input_contains_string(0, String::new()),
                )
                .add_named_assertion(
                    "the input takes a message to the agent",
                    |app, window_id| {
                        let input = single_input_view_for_tab(app, window_id, 0);
                        input.read(app, |input, ctx| {
                            async_assert!(input.input_type(ctx).is_ai())
                        })
                    },
                ),
        )
        .with_step(
            new_step_with_default_assertions("Tab indents a message to the agent")
                .with_key_press("tab")
                .add_assertion(input_contains_string(0, "    ".to_owned())),
        )
}

/// With the cursor inside a command, Tab opens the menu, which says so when there are no
/// candidates; Shift-Tab in the menu does nothing.
pub fn test_merged_tab_mid_line() -> Builder {
    merged_tab_builder()
        .with_step(
            new_step_with_default_assertions("Type a command and move into it")
                .with_typed_characters(&["ls tabfix_ -l"])
                .with_keystrokes(&["left", "left", "left"])
                .add_assertion(input_contains_string(0, "ls tabfix_ -l".to_owned())),
        )
        .with_step(
            new_step_with_default_assertions("Tab opens the menu")
                .with_key_press("tab")
                .set_timeout(Duration::from_secs(20))
                .add_named_assertion("the menu is open", tab_completions_menu_is_open(0, true))
                .add_named_assertion("the rows", menu_rows(&[FIRST, SECOND], 0)),
        )
        .with_step(
            new_step_with_default_assertions("Shift-Tab does nothing in the menu")
                .with_key_press("shift-tab")
                .add_named_assertion("the menu is open", tab_completions_menu_is_open(0, true))
                .add_named_assertion("the selection is kept", menu_rows(&[FIRST, SECOND], 0))
                .add_named_assertion(
                    "the input is unchanged",
                    input_contains_string(0, "ls tabfix_ -l".to_owned()),
                ),
        )
        .with_step(
            new_step_with_default_assertions("Tab accepts the row without a space")
                .with_key_press("tab")
                .add_named_assertion("the menu is closed", tab_completions_menu_is_open(0, false))
                .add_assertion(input_contains_string(0, format!("ls {FIRST} -l"))),
        )
        .with_step(clear_input("Clear the input"))
        .with_step(
            new_step_with_default_assertions("Type a command with no candidates and move into it")
                .with_typed_characters(&["ls zzqq -l"])
                .with_keystrokes(&["left", "left", "left"])
                .add_assertion(input_contains_string(0, "ls zzqq -l".to_owned())),
        )
        .with_step(
            new_step_with_default_assertions("Tab opens a menu that says there are none")
                .with_key_press("tab")
                .set_timeout(Duration::from_secs(20))
                .add_named_assertion("the menu is open", tab_completions_menu_is_open(0, true))
                .add_named_assertion("its text", menu_text("No completions")),
        )
}

/// The long-press time set in the settings is the threshold between a short and a long press.
pub fn test_merged_tab_long_press_time_setting() -> Builder {
    merged_tab_builder()
        .with_step(set_long_press(1000))
        .with_step(type_and_wait_for_gray("ls tabfix_", "alpha.txt", Some(1)))
        .with_step(
            new_step_with_default_assertions("Held for less than 1000 ms, Tab takes the gray text")
                .with_key_held("tab", Duration::from_millis(600))
                .add_named_assertion("no menu", tab_completions_menu_is_open(0, false))
                .add_assertion(input_contains_string(0, format!("ls {FIRST} "))),
        )
        .with_step(clear_input("Clear the input"))
        .with_step(set_long_press(150))
        .with_step(type_and_wait_for_gray("ls tabfix_", "alpha.txt", Some(1)))
        .with_step(
            new_step_with_default_assertions("Held for more than 150 ms, Tab opens the menu")
                .with_key_held("tab", Duration::from_millis(300))
                .add_named_assertion("the menu is open", tab_completions_menu_is_open(0, true))
                .add_named_assertion(
                    "the input is unchanged",
                    input_contains_string(0, "ls tabfix_".to_owned()),
                ),
        )
}
