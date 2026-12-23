// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The permission setup as a user meets it, in English and in Simplified Chinese: the dialog
//! with its five rows, and the row of the Privacy page that opens it again. Each screen is
//! photographed. Only macOS has the permission setup.
//!
//! The pictures are taken from the window's own frames, so the test needs a real display:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_permission_setup
//! ```
//!
//! The states the rows show are those of the test binary, which the system knows by the
//! program that started it, not those of an installed ZapNG.

use std::time::Duration;

use warp::integration_testing::permission_setup::{close_permission_setup, open_permission_setup};
use warp::integration_testing::settings::open_settings_page;
use warp::integration_testing::ssh_profiles::{
    start_in_english, start_in_simplified_chinese, wait_for_workspace,
};
use warp::settings_view::SettingsSection;
use warpui_core::integration::TestStep;

use crate::Builder;

fn shot(file: String) -> TestStep {
    TestStep::new(&format!("Screenshot {file}"))
        .with_take_screenshot(file)
        .set_post_step_pause(Duration::from_secs(1))
}

fn pictures(tag: &str) -> Builder {
    Builder::new()
        .with_real_display()
        .with_timeout(Duration::from_secs(2 * 60))
        .set_should_run_test(|| cfg!(target_os = "macos"))
        .with_step(wait_for_workspace())
        .with_step(open_permission_setup())
        .with_step(shot(format!("permission-setup-{tag}-01-dialog.png")))
        .with_step(close_permission_setup())
        .with_step(open_settings_page(SettingsSection::Privacy))
        .with_step(shot(format!("permission-setup-{tag}-02-privacy-page.png")))
        .with_step(open_permission_setup())
        .with_step(shot(format!(
            "permission-setup-{tag}-03-dialog-over-settings.png"
        )))
        .with_step(close_permission_setup())
}

pub fn test_permission_setup() -> Builder {
    start_in_english();
    pictures("en")
}

pub fn test_permission_setup_zh_cn() -> Builder {
    start_in_simplified_chinese();
    pictures("zh-cn")
}
