// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use anyhow::anyhow;

use super::*;

#[test]
fn an_error_without_a_kind_of_its_own_shows_its_text_and_causes() {
    let error = Error::Other(
        anyhow!("curl: (22) The requested URL returned error: 404")
            .context("could not download the SHA-256 of the remote server"),
    );
    let shown = error.user_facing_error(SetupStage::InstallBinary);
    assert_eq!(shown.body, "Failed to install SSH extension");
    assert_eq!(
        shown.detail.as_deref(),
        Some(
            "could not download the SHA-256 of the remote server: \
             curl: (22) The requested URL returned error: 404"
        )
    );
}

#[test]
fn a_long_detail_is_cut() {
    let error = Error::ScriptFailed {
        exit_code: 1,
        stderr: "é".repeat(MAX_STDERR_DISPLAY_CHARS + 10),
    };
    let detail = error
        .user_facing_error(SetupStage::InstallBinary)
        .detail
        .unwrap();
    let expected = format!(
        "Script exited with code 1: {}…",
        "é".repeat(MAX_STDERR_DISPLAY_CHARS)
    );
    assert_eq!(detail, expected);
    let short = Error::Other(anyhow!("short"));
    assert_eq!(
        short
            .user_facing_error(SetupStage::Launch)
            .detail
            .as_deref(),
        Some("short")
    );
}
