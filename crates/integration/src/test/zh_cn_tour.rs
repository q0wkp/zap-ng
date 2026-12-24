// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Walks through the interface in Simplified Chinese and takes a picture of every screen a
//! user meets, so that texts left in English can be found: the terminal and its menus, the
//! find bar, the tab bar's menus, the command palette, the theme chooser, the side panels,
//! the dialogs, a toast, the left panel's views, the agent, the editors of Drive's objects,
//! and every page of the settings with two searches.
//!
//! The pictures are taken from the window's own frames, so the test needs a real display,
//! and is run by hand:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_zh_cn_tour
//! ```
//!
//! They land in `<DIRECTORY>/test_zh_cn_tour/<time of the run>/`, named
//! `zh-<NN>-<surface>.png` in the order of the walk. Nothing here signs in or connects
//! anywhere, and nothing is written outside the test's own directory.

use std::time::Duration;

use warp::integration_testing::ssh_profiles::{start_in_simplified_chinese, wait_for_workspace};
use warp::integration_testing::zh_cn_tour::zh_cn_tour_steps;

use crate::Builder;

/// The walk takes under three minutes. One that stands still is ended here, and the step it
/// stood at printed.
const LIMIT: Duration = Duration::from_secs(5 * 60);

pub fn test_zh_cn_tour() -> Builder {
    start_in_simplified_chinese();
    Builder::new()
        .with_real_display()
        .with_timeout(LIMIT)
        .with_step(wait_for_workspace())
        .with_steps(zh_cn_tour_steps())
}
