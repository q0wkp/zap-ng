// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A plugin that runs long, as a user meets it in the plugin settings: it is shown running, then
//! not responding, with a notice that offers to stop it, then running again after its next sign
//! of life; and Stop stops it at once, in the settings and on the notice. Each state is
//! photographed, in English and in Simplified Chinese.
//!
//! The pictures are taken from the window's own frames, so the test needs a real display:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_plugin_runs
//! ```

use std::time::Duration;

use warp::integration_testing::plugins::{
    RunState, install_probe_plugin, start_probe_plugin, stop_probe_plugin,
    stop_probe_plugin_on_toast, wait_for_probe_plugin,
};
use warp::integration_testing::settings::open_settings_page;
use warp::integration_testing::ssh_profiles::{
    start_in_english, start_in_simplified_chinese, wait_for_workspace,
};
use warp::settings_view::SettingsSection;
use warpui_core::integration::TestStep;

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
        .with_timeout(Duration::from_secs(5 * 60))
        .with_setup(|_| install_probe_plugin())
        .with_step(wait_for_workspace())
        .with_step(open_settings_page(SettingsSection::Plugins))
        .with_step(start_probe_plugin())
        .with_step(wait_for_probe_plugin(Some(RunState::Running), SOON))
        .with_step(shot(tag, "01-running"))
        .with_step(wait_for_probe_plugin(Some(RunState::NotResponding), LONG))
        .with_step(shot(tag, "02-not-responding"))
        .with_step(wait_for_probe_plugin(Some(RunState::Running), LONG))
        .with_step(shot(tag, "03-running-again"))
        .with_step(stop_probe_plugin())
        .with_step(wait_for_probe_plugin(None, SOON))
        .with_step(shot(tag, "04-stopped"))
        .with_step(start_probe_plugin())
        .with_step(wait_for_probe_plugin(Some(RunState::NotResponding), LONG))
        .with_step(stop_probe_plugin_on_toast())
        .with_step(wait_for_probe_plugin(None, SOON))
        .with_step(shot(tag, "05-stopped-on-toast"))
}

pub fn test_plugin_runs() -> Builder {
    start_in_english();
    plugin_runs("en")
}

pub fn test_plugin_runs_zh_cn() -> Builder {
    start_in_simplified_chinese();
    plugin_runs("zh")
}
