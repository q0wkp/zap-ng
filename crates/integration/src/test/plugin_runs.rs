// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A plugin that runs long, as a user meets it in the plugin settings: it is shown running, then
//! not responding, with a notice that offers to stop it or to ignore that, then running again after
//! its next sign of life. Once ignored, or its notice closed, it is a warning in the settings alone,
//! until it is started again; and Stop stops it at once, in the settings and on the notice. And a
//! plugin whose memory the user limits on its own page: it is stopped once it goes over the limit.
//! And one that hangs before the main window opens, where no window can be shown: it is stopped by
//! itself, and the main window tells of it. Each state is photographed, in English and in
//! Simplified Chinese.
//!
//! The pictures are taken from the window's own frames, so the test needs a real display:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_plugin_runs
//! ```

use std::path::Path;
use std::time::Duration;

use warp::integration_testing::plugins::{
    FailureShown, RunState, answer_where_to_save, change_memory_limit_on_toast,
    click_plugin_failure_text, close_plugin_failure, close_probe_plugin_toast,
    ignore_probe_plugin_on_toast, install_probe_plugin, leave_plugin_page, open_probe_plugin_page,
    run_hanging_probe_plugin, save_plugin_failure, start_probe_plugin,
    start_probe_plugin_that_takes_memory, stop_probe_plugin, stop_probe_plugin_on_toast,
    switch_memory_limit, type_memory_limit, wait_for_memory_limit, wait_for_plugin_failure,
    wait_for_probe_plugin, wait_for_probe_plugin_toast,
};
use warp::integration_testing::settings::open_settings_page;
use warp::integration_testing::ssh_profiles::{
    resize_window, start_in_english, start_in_simplified_chinese, wait_for_workspace,
};
use warp::settings_view::SettingsSection;
use warpui_core::event::{Event, ModifiersState};
use warpui_core::geometry::vector::vec2f;
use warpui_core::integration::{AssertionOutcome, TestSetupUtils, TestStep};

use crate::Builder;

const SOON: Duration = Duration::from_secs(5);

/// A plugin counts as not responding after 30 seconds.
const LONG: Duration = Duration::from_secs(60);

fn shot(tag: &str, name: &str) -> TestStep {
    let file = format!("{tag}-{name}.png");
    TestStep::new(&format!("Screenshot {file}"))
        .with_take_screenshot(&file)
        .set_post_step_pause(Duration::from_millis(500))
}

fn plugin_runs(tag: &str) -> Builder {
    Builder::new()
        .with_real_display()
        .with_timeout(Duration::from_secs(8 * 60))
        .with_setup(|_| install_probe_plugin())
        .with_step(wait_for_workspace())
        .with_step(open_settings_page(SettingsSection::Plugins))
        .with_step(start_probe_plugin())
        .with_step(wait_for_probe_plugin(Some(RunState::Running), SOON))
        .with_step(shot(tag, "01-running"))
        .with_step(wait_for_probe_plugin(Some(RunState::NotResponding), LONG))
        .with_step(wait_for_probe_plugin_toast(true))
        .with_step(shot(tag, "02-not-responding"))
        .with_step(ignore_probe_plugin_on_toast())
        .with_step(wait_for_probe_plugin_toast(false))
        .with_step(shot(tag, "03-ignored"))
        .with_step(wait_for_probe_plugin(Some(RunState::Running), LONG))
        .with_step(shot(tag, "04-running-again"))
        .with_step(wait_for_probe_plugin(Some(RunState::NotResponding), LONG))
        .with_step(shot(tag, "05-still-ignored"))
        .with_step(wait_for_probe_plugin_toast(false))
        .with_step(stop_probe_plugin())
        .with_step(wait_for_probe_plugin(None, SOON))
        .with_step(shot(tag, "06-stopped"))
        // The next run asks again, also in a window as narrow as it gets.
        .with_step(start_probe_plugin())
        .with_step(resize_window(480., 600.))
        .with_step(wait_for_probe_plugin(Some(RunState::NotResponding), LONG))
        .with_step(wait_for_probe_plugin_toast(true))
        .with_step(shot(tag, "07-narrow"))
        .with_step(resize_window(1280., 800.))
        .with_step(close_probe_plugin_toast())
        .with_step(wait_for_probe_plugin(Some(RunState::Running), LONG))
        .with_step(wait_for_probe_plugin(Some(RunState::NotResponding), LONG))
        .with_step(shot(tag, "08-closed"))
        .with_step(wait_for_probe_plugin_toast(false))
        .with_step(stop_probe_plugin())
        .with_step(wait_for_probe_plugin(None, SOON))
        .with_step(start_probe_plugin())
        .with_step(wait_for_probe_plugin(Some(RunState::NotResponding), LONG))
        .with_step(stop_probe_plugin_on_toast())
        .with_step(wait_for_probe_plugin(None, SOON))
        .with_step(shot(tag, "09-stopped-on-toast"))
}

pub fn test_plugin_runs() -> Builder {
    start_in_english();
    plugin_runs("en")
}

pub fn test_plugin_runs_zh_cn() -> Builder {
    start_in_simplified_chinese();
    plugin_runs("zh")
}

fn plugin_memory_limit(tag: &str) -> Builder {
    Builder::new()
        .with_real_display()
        .with_timeout(Duration::from_secs(3 * 60))
        .with_setup(|_| install_probe_plugin())
        .with_step(wait_for_workspace())
        .with_step(open_settings_page(SettingsSection::Plugins))
        .with_step(shot(tag, "11-plugin-row"))
        .with_step(open_probe_plugin_page())
        .with_step(shot(tag, "12-memory-limit-off"))
        .with_step(switch_memory_limit())
        .with_step(wait_for_memory_limit(Some("512 MB")))
        .with_step(shot(tag, "13-memory-limit-on"))
        .with_step(type_memory_limit("512 MB".len(), "lots"))
        .with_step(shot(tag, "14-memory-limit-no-amount"))
        .with_step(type_memory_limit("lots".len(), "5 GB"))
        .with_step(shot(tag, "15-memory-limit-too-much"))
        // Neither was saved.
        .with_step(wait_for_memory_limit(Some("512 MB")))
        .with_step(type_memory_limit("5 GB".len(), "64").with_keystrokes(&["enter"]))
        .with_step(wait_for_memory_limit(Some("64 MB")))
        .with_step(leave_plugin_page())
        .with_step(start_probe_plugin_that_takes_memory())
        .with_step(wait_for_probe_plugin(None, SOON))
        .with_step(shot(tag, "16-over-memory-limit"))
        .with_step(change_memory_limit_on_toast())
        .with_step(shot(tag, "17-page-from-toast"))
        .with_step(switch_memory_limit())
        .with_step(wait_for_memory_limit(None))
        .with_step(leave_plugin_page())
        // Without the limit it finishes.
        .with_step(start_probe_plugin_that_takes_memory())
        .with_step(wait_for_probe_plugin(None, SOON))
        .with_step(shot(tag, "18-finished-without-limit"))
}

pub fn test_plugin_memory_limit() -> Builder {
    start_in_english();
    plugin_memory_limit("en")
}

pub fn test_plugin_memory_limit_zh_cn() -> Builder {
    start_in_simplified_chinese();
    plugin_memory_limit("zh")
}

/// Has the plugin hang and be given up before the test's window opens, since no other can: the
/// small one gets no display.
fn give_up_a_plugin(utils: &mut TestSetupUtils) {
    install_probe_plugin();
    let home = std::env::var("HOME").expect("the test has a home directory");
    let programs = Path::new(&home).join("programs");
    std::fs::create_dir_all(&programs).expect("the directory can be made");
    // Without a program that asks where to save, ZapNG would choose the place itself.
    std::fs::write(programs.join("zenity"), "").expect("the program can be written");
    let path = std::env::var("PATH").unwrap_or_default();
    utils.set_env("PATH", Some(format!("{}:{path}", programs.display())));

    let displays = ["DISPLAY", "WAYLAND_DISPLAY"].map(|name| (name, std::env::var(name).ok()));
    for (name, _) in &displays {
        utils.set_env(*name, None::<&str>);
    }
    run_hanging_probe_plugin();
    for (name, display) in displays {
        utils.set_env(name, display);
    }
}

fn click_beside_the_dialog() -> TestStep {
    let (position, modifiers) = (vec2f(12., 400.), ModifiersState::default());
    TestStep::new("Click beside the dialog")
        .with_event(Event::LeftMouseDown {
            position,
            modifiers,
            click_count: 1,
            is_first_mouse: false,
        })
        .with_event(Event::LeftMouseUp {
            position,
            modifiers,
        })
}

fn check_the_saved_file() -> TestStep {
    TestStep::new("Read the saved file").add_named_assertion("it says what happened", |_, _| {
        let home = std::env::var("HOME").unwrap_or_default();
        let file = Path::new(&home).join("details.txt");
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let missing = [
            "Call: hang\nStep: themes\nProgress: 25.0 %\n",
            "it did not respond, and no window could show that\n",
            "Window 2: ",
            "reading ~/themes/2.yaml\n",
        ]
        .into_iter()
        .find(|part| !text.contains(part));
        match missing {
            None if !text.contains(&home) => AssertionOutcome::Success,
            None => AssertionOutcome::failure(format!("it has the home directory: {text}")),
            Some(part) => AssertionOutcome::failure(format!("{part:?} is not in {text}")),
        }
    })
}

fn plugin_failure(tag: &str) -> Builder {
    Builder::new()
        .with_real_display()
        .with_timeout(Duration::from_secs(3 * 60))
        .with_setup(give_up_a_plugin)
        .with_step(wait_for_workspace())
        .with_step(wait_for_plugin_failure(FailureShown::Open))
        .with_step(shot(tag, "21-failed"))
        .with_step(save_plugin_failure())
        .with_step(wait_for_plugin_failure(FailureShown::Asking))
        .with_step(answer_where_to_save(Some("no such folder/details.txt")))
        .with_step(wait_for_plugin_failure(FailureShown::NotSaved))
        .with_step(shot(tag, "22-not-saved"))
        // The user thinks better of it: nothing changes.
        .with_step(save_plugin_failure())
        .with_step(wait_for_plugin_failure(FailureShown::Asking))
        .with_step(answer_where_to_save(None))
        .with_step(wait_for_plugin_failure(FailureShown::NotSaved))
        .with_step(save_plugin_failure())
        .with_step(wait_for_plugin_failure(FailureShown::Asking))
        .with_step(answer_where_to_save(Some("details.txt")))
        .with_step(wait_for_plugin_failure(FailureShown::Saved))
        .with_step(check_the_saved_file())
        .with_step(shot(tag, "23-saved"))
        // Nothing but its button closes it.
        .with_step(TestStep::new("Press Esc and Enter").with_keystrokes(&["escape", "enter"]))
        .with_step(click_plugin_failure_text())
        .with_step(
            TestStep::new("Press them in the text").with_keystrokes(&["escape", "enter", "x"]),
        )
        .with_step(click_beside_the_dialog())
        .with_step(wait_for_plugin_failure(FailureShown::Saved))
        .with_step(resize_window(480., 400.))
        .with_step(shot(tag, "24-small-window"))
        .with_step(close_plugin_failure())
        .with_step(wait_for_plugin_failure(FailureShown::No))
        .with_step(shot(tag, "25-closed"))
}

pub fn test_plugin_failure() -> Builder {
    start_in_english();
    plugin_failure("en")
}

pub fn test_plugin_failure_zh_cn() -> Builder {
    start_in_simplified_chinese();
    plugin_failure("zh")
}
