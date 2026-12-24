// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Walks through the views of the SSH profile manager and takes a picture of each state, so
//! that they can be looked at: the profile tree in the left panel, the profile selector, the
//! editor of a profile, a group and the global defaults, the settings page, the dialogs for
//! ssh's questions, the zmx sessions of this computer and of a profile, the toolbar of a
//! session with its zmx sessions, and the SFTP pane whose connection failed.
//!
//! The pictures are taken from the window's own frames, so the tests need a real display,
//! and are run by hand:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_ssh_profiles_ui
//! ```
//!
//! They land in `<DIRECTORY>/<test name>/<time of the run>/`, named by view and state.
//! Nothing here connects anywhere or reaches the keychain: the profiles name hosts that do
//! not exist, their secrets are kept in memory, and every question is declined. Where the
//! computer running the test has zmx, two zmx sessions are created on it for the pictures,
//! apart from the user's in a `ZMX_DIR` of the test's own, and ended afterwards.

use std::time::Duration;

use warp::integration_testing::leftovers;
use warp::integration_testing::ssh_profiles::{
    changed_host_key_steps, editor_brief_steps, editor_steps, empty_state_steps,
    prompt_brief_steps, prompt_steps, resize_window, seed_profiles, selector_brief_steps,
    selector_steps, session_toolbar_steps, settings_brief_steps, settings_steps,
    sftp_failure_steps, start_in_english, start_in_simplified_chinese, tree_brief_steps,
    tree_steps, tree_zmx_steps, wait_for_workspace, write_openssh_config,
};

use crate::Builder;

/// The window of the second part of the walk: about the smallest a user works in.
const SMALL_WINDOW: (f32, f32) = (900., 600.);
/// The window of the last part, as large as the test's window starts.
const LARGE_WINDOW: (f32, f32) = (1280., 800.);

fn builder() -> Builder {
    Builder::new()
        .with_real_display()
        .with_timeout(Duration::from_secs(10 * 60))
        .with_setup(|utils| {
            write_openssh_config(&utils.test_dir());
            utils.set_env("ZMX_DIR", Some(leftovers::make_zmx_dir("ui")));
        })
        .with_step(wait_for_workspace())
        .with_step(seed_profiles())
}

/// Every view in every state, in English, then the views again in a small window, then the
/// states with no profile at all, and last what stands in a terminal tab: the toolbar of a
/// session and the SFTP pane that could not connect.
pub fn test_ssh_profiles_ui() -> Builder {
    start_in_english();
    let (width, height) = SMALL_WINDOW;
    builder()
        .with_steps(tree_steps("en"))
        .with_steps(tree_zmx_steps("en"))
        .with_steps(selector_steps("en"))
        .with_steps(editor_steps("en"))
        .with_steps(settings_steps("en"))
        .with_steps(prompt_steps("en"))
        .with_steps(changed_host_key_steps("en"))
        .with_step(seed_profiles())
        .with_step(resize_window(width, height))
        .with_steps(editor_brief_steps("small"))
        .with_steps(selector_brief_steps("small"))
        .with_steps(settings_brief_steps("small"))
        .with_steps(prompt_brief_steps("small"))
        .with_steps(empty_state_steps("small"))
        .with_step(resize_window(LARGE_WINDOW.0, LARGE_WINDOW.1))
        .with_step(seed_profiles())
        .with_steps(session_toolbar_steps("en"))
        .with_steps(sftp_failure_steps("en"))
}

/// The views in Simplified Chinese: the tree and its menus, the selector, the editor tab by
/// tab, the settings page and two of the dialogs.
pub fn test_ssh_profiles_ui_zh_cn() -> Builder {
    start_in_simplified_chinese();
    builder()
        .with_steps(tree_brief_steps("zh"))
        .with_steps(tree_zmx_steps("zh"))
        .with_steps(selector_brief_steps("zh"))
        .with_steps(editor_brief_steps("zh"))
        .with_steps(settings_brief_steps("zh"))
        .with_steps(prompt_brief_steps("zh"))
        .with_steps(changed_host_key_steps("zh"))
        .with_steps(empty_state_steps("zh"))
        .with_step(seed_profiles())
        .with_steps(session_toolbar_steps("zh"))
        .with_steps(sftp_failure_steps("zh"))
}
