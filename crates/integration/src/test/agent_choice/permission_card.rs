// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The card on which Claude Code and Codex ask for a permission, answered as the user does it, in
//! English and in Simplified Chinese: a command, an edit with its diff, a plan with more options
//! than fit and a fetch, with the keyboard and the mouse, and "Auto-approve for this session"
//! turned on while a question is open and in the menu below the input. What counts is what the scripted agent was told, which it
//! writes to its log. Each state is photographed where the test runs on a real display:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_agent_permission_card
//! ```

use warp::integration_testing::external_question::{
    auto_approve_position_id, is_option_in_view, option_position_id, options_center, shown_question,
};
use warp::integration_testing::ssh_profiles::{resize_window, start_in_simplified_chinese};
use warpui_core::Event;
use warpui_core::geometry::vector::vec2f;

use super::*;

/// The number of options of the plan, and the index of the one the test clicks at its end.
const PLAN_OPTIONS: usize = 12;
const KEEP_PLANNING: usize = 10;

/// What the agent is told in the turn answered by the user, and in one under auto-approve.
const FIRST_TURN: &[(&str, &str)] = &[
    ("call-1", "allow-once"),
    ("ask-edit", "session"),
    ("ask-plan", "plan"),
    ("ask-fetch", "allow"),
];
const AUTO_APPROVED_TURN: &[(&str, &str)] = &[
    ("call-1", "allow-once"),
    ("ask-edit", "accept"),
    ("ask-plan", "default"),
    ("ask-fetch", "allow"),
];

/// Waits until the agent has been told exactly `expected`: the tool call and the option's id of
/// each of its requests, in order.
pub(super) fn assert_told(
    log: AdapterLog,
    expected: impl Into<Vec<(&'static str, &'static str)>>,
) -> TestStep {
    let expected = expected.into();
    TestStep::new(&format!("The agent was told {expected:?}"))
        .set_timeout(Duration::from_secs(30))
        .add_named_assertion("the agent got the user's answers", move |_, _| {
            let told: Vec<(String, String)> = read_requests(&log.path())
                .into_iter()
                .filter(|record| record["method"] == "session/request_permission")
                .map(|record| {
                    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
                    (
                        text(&record["toolCallId"]),
                        text(&record["outcome"]["optionId"]),
                    )
                })
                .collect();
            let is_expected = told.len() == expected.len()
                && told
                    .iter()
                    .zip(&expected)
                    .all(|((call, option), expected)| {
                        (call.as_str(), option.as_str()) == *expected
                    });
            async_assert!(is_expected, "the agent was told {told:?}")
        })
}

/// The agent reads and writes files itself, so the client offers it neither.
fn assert_offers_no_file_access(log: AdapterLog) -> TestStep {
    TestStep::new("The agent is offered no file access")
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion("both capabilities are off", move |_, _| {
            let offered: Vec<Value> = read_requests(&log.path())
                .into_iter()
                .filter(|record| record["method"] == "initialize")
                .map(|record| record["params"]["clientCapabilities"]["fs"].clone())
                .collect();
            let off = json!({"readTextFile": false, "writeTextFile": false});
            async_assert!(offered == [off], "the agent was offered {offered:?}")
        })
}

/// Waits for the card that asks about `title`, with the agent's options from `first_option` to
/// `last_option` and the keyboard on it.
pub(super) fn wait_for_question(
    title: &'static str,
    count: usize,
    first_option: &'static str,
    last_option: &'static str,
) -> TestStep {
    TestStep::new(&format!("Wait for the question {title:?}"))
        .set_timeout(Duration::from_secs(60))
        .add_named_assertion(
            "the card is shown and has the focus",
            move |app, window_id| {
                let question = shown_question(app, window_id);
                async_assert!(
                    question.as_ref().is_some_and(|question| {
                        question.title == title
                            && question.is_focused
                            && question.options.len() == count
                            && question
                                .options
                                .first()
                                .is_some_and(|name| name == first_option)
                            && question
                                .options
                                .last()
                                .is_some_and(|name| name == last_option)
                    }),
                    "expected {title:?}, found {question:?}"
                )
            },
        )
}

pub(super) fn assert_no_question() -> TestStep {
    TestStep::new("No question is open").add_named_assertion("no card", |app, window_id| {
        let question = shown_question(app, window_id);
        async_assert!(question.is_none(), "still open: {question:?}")
    })
}

pub(super) fn press(keys: &[&str]) -> TestStep {
    TestStep::new(&format!("Press {keys:?}")).with_keystrokes(keys)
}

fn turn_wheel_over_options(delta: f32) -> TestStep {
    TestStep::new(&format!("Turn the wheel by {delta} over the options"))
        .with_event_fn(move |app, window_id| Event::ScrollWheel {
            position: options_center(app, window_id),
            delta: vec2f(0., delta),
            precise: true,
            modifiers: Default::default(),
        })
        .set_post_step_pause(Duration::from_millis(500))
}

fn assert_in_view(index: usize, expected: bool) -> TestStep {
    TestStep::new(&format!("Option {index} is in view: {expected}")).add_named_assertion(
        "the option's place",
        move |app, window_id| {
            async_assert!(
                is_option_in_view(app, window_id, index) == expected,
                "option {index} should be in view: {expected}"
            )
        },
    )
}

pub(super) fn right_click_below_the_input() -> TestStep {
    TestStep::new("Right-click below the input")
        .with_right_click_on_saved_position_fn(|app, window_id| {
            let terminal_view = single_terminal_view_for_tab(app, window_id, 0);
            terminal_view.read(app, |terminal, ctx| {
                terminal.input().as_ref(ctx).prompt_save_position_id()
            })
        })
        .set_post_step_pause(Duration::from_millis(500))
}

/// `tag` begins the names of the pictures, and `auto_approve_item` is the menu item's text.
fn permission_card(tag: &'static str, auto_approve_item: &'static str) -> Builder {
    let shot = |name: &str| {
        TestStep::new(&format!("Photograph {name}"))
            .with_take_screenshot(format!("permission-card-{tag}-{name}.png"))
            .set_post_step_pause(Duration::from_secs(1))
    };
    let click_auto_approve_item = || {
        TestStep::new("Click Auto-approve for this session in the menu")
            .with_click_on_saved_position(auto_approve_item)
            .set_post_step_pause(Duration::from_millis(500))
    };
    let sandbox = AcpSandbox::asking();
    let log = sandbox.claude_log();
    let fake = start_fake_model(plain_reply);
    harness_builder(sandbox, &fake)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_step(resize_window(1100., 850.))
        .with_step(enter_agent_view())
        .with_step(choose_agent_from_footer(TestHarness::Claude))
        .with_step(submit_prompt("tidy up"))
        .with_step(assert_offers_no_file_access(log.clone()))
        // A command, answered with Enter.
        .with_step(wait_for_question("List files", 3, "Allow once", "Reject"))
        .with_step(shot("01-command"))
        .with_step(resize_window(480., 560.))
        .with_step(shot("01-command-narrow-window"))
        .with_step(resize_window(1100., 850.))
        .with_step(assert_told(log.clone(), []))
        .with_step(press(&["enter"]))
        .with_step(assert_told(log.clone(), [("call-1", "allow-once")]))
        // An edit, answered with a digit.
        .with_step(wait_for_question(
            "Editing files",
            3,
            "Yes, proceed",
            "No, and tell Codex what to do differently",
        ))
        .with_step(shot("02-edit"))
        .with_step(press(&["2"]))
        .with_step(assert_told(
            log.clone(),
            [("call-1", "allow-once"), ("ask-edit", "session")],
        ))
        // A plan with more options than fit, answered with a click on one that was out of view.
        .with_step(wait_for_question(
            "Ready to code?",
            PLAN_OPTIONS,
            "Yes, and use mode 1, whose name is long enough that it does not fit on one line of a \
             narrow pane",
            "Something this client does not know",
        ))
        .with_step(assert_in_view(0, true))
        .with_step(assert_in_view(KEEP_PLANNING, false))
        .with_step(shot("03-plan"))
        .with_step(press(&["down"; KEEP_PLANNING]).set_post_step_pause(Duration::from_millis(500)))
        .with_step(assert_in_view(KEEP_PLANNING, true))
        .with_step(assert_in_view(0, false))
        .with_step(turn_wheel_over_options(5000.))
        .with_step(assert_in_view(0, true))
        .with_step(resize_window(640., 560.))
        .with_step(shot("04-plan-small-window"))
        .with_step(resize_window(1100., 850.))
        .with_step(turn_wheel_over_options(-5000.))
        .with_step(assert_in_view(KEEP_PLANNING, true))
        .with_step(shot("05-plan-scrolled"))
        .with_step(
            TestStep::new("Click an option").with_click_on_saved_position_fn(|app, window_id| {
                option_position_id(app, window_id, KEEP_PLANNING)
            }),
        )
        .with_step(assert_told(
            log.clone(),
            [
                ("call-1", "allow-once"),
                ("ask-edit", "session"),
                ("ask-plan", "plan"),
            ],
        ))
        // A fetch, answered by turning auto-approve on with the card's button.
        .with_step(wait_for_question("Fetch example.com", 2, "Yes", "No"))
        .with_step(shot("06-fetch"))
        .with_step(
            TestStep::new("Click the card's auto-approve button").with_click_on_saved_position_fn(
                |app, window_id| auto_approve_position_id(app, window_id),
            ),
        )
        .with_step(assert_told(log.clone(), FIRST_TURN))
        .with_step(assert_no_question())
        .with_step(wait_for_last_exchange_text(
            "Done. The directory",
            Duration::from_secs(30),
        ))
        // The menu below the input, which is back, has the same switch: off, and on again.
        .with_step(right_click_below_the_input())
        .with_step(shot("07-menu-on"))
        .with_step(click_auto_approve_item())
        .with_step(right_click_below_the_input())
        .with_step(shot("08-menu-off"))
        .with_step(click_auto_approve_item())
        // The next turn asks the same and is answered without the user, each request once.
        .with_step(submit_prompt("again"))
        .with_step(assert_told(
            log.clone(),
            [FIRST_TURN, AUTO_APPROVED_TURN].concat(),
        ))
        .with_step(assert_no_question())
        .with_step(wait_for_last_exchange_text(
            "Done. The directory",
            Duration::from_secs(30),
        ))
        .with_step(shot("09-auto-approved"))
        // Turned off, the questions are back, and Ctrl-C refuses one.
        .with_step(right_click_below_the_input())
        .with_step(click_auto_approve_item())
        .with_step(submit_prompt("once more"))
        .with_step(wait_for_question("List files", 3, "Allow once", "Reject"))
        .with_step(press(&["ctrl-c"]))
        .with_step(assert_told(
            log,
            [FIRST_TURN, AUTO_APPROVED_TURN, &[("call-1", "reject-once")]].concat(),
        ))
}

pub fn test_agent_permission_card() -> Builder {
    permission_card("en", "Auto-approve for this session")
}

pub fn test_agent_permission_card_zh_cn() -> Builder {
    // Before the builder, which would load the English texts: the first language loaded stays.
    start_in_simplified_chinese();
    permission_card("zh-cn", "本会话自动批准")
}
