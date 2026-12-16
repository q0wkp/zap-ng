// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The shell of a local terminal moved into a zmx session: `cat` runs in the terminal, Move
//! into a zmx session hands it to a new session, and the pane that attaches to it types to the
//! same `cat`. It takes a picture at each step.
//!
//! It needs a real display and a zmx on the PATH that takes over a terminal (`zmx help`
//! lists `--pty-fd`), and is skipped otherwise. Its sessions are kept apart from the user's
//! in a `ZMX_DIR` of the test's own. It is run by hand:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_move_shell_into_zmx
//! ```

use std::path::PathBuf;
use std::time::Duration;

use warp::integration_testing::ssh_profiles::start_in_english;
use warp::integration_testing::zmx_move::{
    MOVED_PROGRAM, move_into_zmx_steps, run_zmx, zmx_takes_a_pty,
};

use crate::Builder;

/// The test's `ZMX_DIR`. Not under the test's home, whose path is too long for the sockets
/// zmx makes in it.
fn zmx_dir() -> PathBuf {
    std::env::temp_dir().join(format!("zap-ng-zmx-move-{}", std::process::id()))
}

pub fn test_move_shell_into_zmx() -> Builder {
    start_in_english();
    Builder::new()
        .with_real_display()
        .set_should_run_test(zmx_takes_a_pty)
        .with_timeout(Duration::from_secs(3 * 60))
        .with_setup(|utils| {
            let _ = std::fs::create_dir_all(zmx_dir());
            utils.set_env("ZMX_DIR", Some(zmx_dir()));
        })
        .with_cleanup(|_| {
            run_zmx(&["kill", MOVED_PROGRAM]);
            let _ = std::fs::remove_dir_all(zmx_dir());
        })
        .with_steps(move_into_zmx_steps("en"))
}
