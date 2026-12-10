// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! An `ssh -N` that only forwards a port, typed into the local shell, becomes one of the
//! program's forwards: the test types two to an sshd it runs on this computer (one to a
//! free port, one to a port it holds), checks that the first carries the sshd's greeting
//! and outlives its tab, that the second fails with ssh's error, and that the port
//! forwarding panel lists and stops them, taking a picture at each step.
//!
//! It needs a real display and an sshd at `/usr/sbin/sshd` that the user may run, and is
//! run by hand:
//!
//! ```sh
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_app_port_forwards
//! ```

use std::collections::HashMap;
use std::time::Duration;

use warp::integration_testing::ssh_profiles::{
    app_forward_steps, can_start_local_sshd, start_in_english, start_local_sshd, stop_local_sshd,
    wait_for_workspace,
};

use crate::Builder;

pub fn test_app_port_forwards() -> Builder {
    start_in_english();
    if can_start_local_sshd() {
        let directory =
            std::env::temp_dir().join(format!("zap-ng-app-forwards-{}", std::process::id()));
        start_local_sshd(&directory);
    }
    Builder::new()
        .with_real_display()
        .with_user_defaults(HashMap::from([(
            "EnableSshWarpification".to_owned(),
            "false".to_owned(),
        )]))
        .set_should_run_test(can_start_local_sshd)
        .with_timeout(Duration::from_secs(4 * 60))
        .with_cleanup(|_| stop_local_sshd())
        .with_step(wait_for_workspace())
        .with_steps(app_forward_steps("en"))
}
