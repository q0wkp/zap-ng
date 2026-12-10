// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Tabby's color schemes in the theme chooser, as a user meets them: the chooser opens on
//! ZapNG's themes, its Tabby tab lists all 193 schemes, and choosing a dark and then a light
//! one stores it and recolors the window. Each screen is photographed.
//!
//! The pictures are taken from the window's own frames, so the test needs a real display:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_tabby_color_schemes
//! ```

use std::time::Duration;

use warp::integration_testing::settings::open_settings_page;
use warp::integration_testing::ssh_profiles::{start_in_english, wait_for_workspace};
use warp::integration_testing::themes::zap_ng_tabby::{
    choose_tabby_scheme, open_theme_chooser, show_group,
};
use warp::settings_view::SettingsSection;
use warp::themes::zap_ng_theme_group::ThemeGroup;
use warpui_core::integration::TestStep;

use crate::Builder;

fn shot(file: &str) -> TestStep {
    TestStep::new(&format!("Screenshot {file}"))
        .with_take_screenshot(file)
        .set_post_step_pause(Duration::from_secs(1))
}

pub fn test_tabby_color_schemes() -> Builder {
    start_in_english();
    Builder::new()
        .with_real_display()
        .with_timeout(Duration::from_secs(5 * 60))
        .with_step(wait_for_workspace())
        .with_step(open_theme_chooser())
        .with_step(shot("tabby-01-chooser-zapng.png"))
        .with_step(show_group(ThemeGroup::Tabby, Some(193)))
        .with_step(shot("tabby-02-tabby-group.png"))
        // Far down the list: the chooser scrolls to it.
        .with_step(choose_tabby_scheme("Tomorrow Night Eighties", false))
        .with_step(shot("tabby-03-dark-tomorrow-night-eighties.png"))
        .with_step(choose_tabby_scheme("TokyoNight Day", true))
        .with_step(shot("tabby-04-light-tokyonight-day.png"))
        .with_step(show_group(ThemeGroup::ZapNg, None))
        .with_step(shot("tabby-05-back-to-zapng.png"))
        .with_step(
            TestStep::new("Close the theme chooser")
                .with_keystrokes(&["escape"])
                .set_post_step_pause(Duration::from_secs(1)),
        )
        .with_step(open_settings_page(SettingsSection::Appearance))
        .with_step(shot("tabby-06-settings-appearance.png"))
}
