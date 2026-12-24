// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The add-on components: their settings page, clicked through from an empty store to an empty
//! store with a picture of each state in a dark and a light theme, and the SSH extension
//! installed over a real ssh connection on a host that cannot download it.
//!
//! The releases are the test's own, served on 127.0.0.1 and signed with a key of its own:
//! nothing is asked of GitHub. The host is an sshd the test starts, with a home of its own.
//! The pictures are taken from the window's own frames, so the tests need a real display, and
//! are run by hand:
//!
//! ```sh
//! cargo build -p zap-ng --bin zap-ng-integration --features integration_tests
//! WARPUI_USE_REAL_DISPLAY_IN_INTEGRATION_TESTS=1 \
//! WARP_INTEGRATION_TEST_ARTIFACTS_DIR=<DIRECTORY> \
//!   cargo run -p integration --bin integration -- test_components_page
//! ```
//!
//! The first line builds the extension that `test_ssh_extension_*` install; those tests are
//! skipped without it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use warp::integration_testing::add_on_components::components_page_steps;
use warp::integration_testing::add_on_components::release_server::{
    PREVIOUS_TAG, TAG, publish_made_up_files, serve_releases,
};
use warp::integration_testing::ssh_profiles::{
    ExtensionSource, can_install_extension, extension_install_steps, start_host_without_downloads,
    start_in_english, start_in_simplified_chinese, wait_for_workspace,
};

use crate::Builder;

pub fn test_components_page() -> Builder {
    start_in_english();
    components_page("en")
}

/// [`test_components_page`] with the Simplified Chinese texts.
pub fn test_components_page_zh_cn() -> Builder {
    start_in_simplified_chinese();
    components_page("zh")
}

fn components_page(tag: &'static str) -> Builder {
    serve_releases();
    publish_made_up_files(PREVIOUS_TAG);
    publish_made_up_files(TAG);
    Builder::new()
        .with_real_display()
        .with_timeout(Duration::from_secs(15 * 60))
        .with_step(wait_for_workspace())
        .with_steps(components_page_steps(tag))
}

/// The host's own download gets no answer, and the file stored on this computer is sent.
pub fn test_ssh_extension_stored() -> Builder {
    install_on_host("stored", ExtensionSource::Stored)
}

/// The same with this computer's own downloads failing too.
pub fn test_ssh_extension_stored_while_offline() -> Builder {
    install_on_host("offline", ExtensionSource::StoredWhileOffline)
}

/// The stored file was changed: it is not sent, and this computer downloads the release's.
pub fn test_ssh_extension_tampered_with() -> Builder {
    install_on_host("tampered", ExtensionSource::TamperedWith)
}

/// Nothing is stored: this computer downloads the file, sends it and keeps it.
pub fn test_ssh_extension_downloaded_here() -> Builder {
    install_on_host("downloaded", ExtensionSource::DownloadedHere)
}

fn install_on_host(tag: &str, source: ExtensionSource) -> Builder {
    start_in_english();
    let can_run = can_install_extension();
    // A short path: it holds the sockets of ssh and of the extension, whose paths have a limit.
    let host = PathBuf::from(format!("/tmp/zap-ng-ext-{}", std::process::id()));
    if can_run {
        start_host_without_downloads(&host);
    }
    Builder::new()
        .with_real_display()
        // Warpify keeps the control socket of its ssh in the .ssh of this home, else the user's.
        .with_setup(move |utils| utils.set_env("ORIGINAL_HOME", Some(&host)))
        .with_user_defaults(HashMap::from([(
            "SshExtensionInstallModeSetting".to_owned(),
            "\"always_install\"".to_owned(),
        )]))
        .set_should_run_test(can_install_extension)
        .with_timeout(Duration::from_secs(5 * 60))
        .with_step(wait_for_workspace())
        // The steps are made also where the test does not run, and need the sshd.
        .with_steps(if can_run {
            extension_install_steps(tag, source)
        } else {
            Vec::new()
        })
}
