// SPDX-FileCopyrightText: 2026 q0wkp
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

#[test]
fn a_release_without_the_file_says_the_version_is_not_published() {
    let url = "https://github.com/q0wkp/zap-ng/releases/download/v2026.12.04.2-dev.3/\
               zap-ng-ssh-extension-2026.12.04.2-dev.3-linux-x86_64.tar.gz.sha256";
    let error = Error::Other(
        anyhow::Error::new(ReleaseDownloadError::NotPublished {
            tag: "v2026.12.04.2-dev.3".into(),
            url: url.into(),
        })
        .context("could not download the SHA-256 of the remote server"),
    );
    assert_eq!(
        error.user_facing_detail(),
        UserFacingDetail::ReleaseNotPublished {
            version: "2026.12.04.2-dev.3".into()
        }
    );
}

#[test]
fn a_failed_download_shows_what_the_downloader_said() {
    let error = Error::Other(
        anyhow::Error::new(ReleaseDownloadError::Failed {
            url: "https://github.com/q0wkp/zap-ng/releases/download/v1/x".into(),
            reason: "curl: (56) Recv failure: Connection reset by peer".into(),
        })
        .context("could not download the SHA-256 of the remote server"),
    );
    assert_eq!(
        error.user_facing_detail(),
        UserFacingDetail::DownloadFailed {
            reason: "curl: (56) Recv failure: Connection reset by peer".into()
        }
    );
}

#[test]
fn a_refused_stored_file_is_named_before_what_kept_a_new_one_from_coming() {
    let error = Error::Other(
        anyhow::Error::new(ReleaseDownloadError::TimedOut {
            url: "https://github.com/q0wkp/zap-ng/releases/download/v1/x".into(),
        })
        .context(StoredFileRefused),
    );
    assert_eq!(
        error.user_facing_detail(),
        UserFacingDetail::StoredFileRefused
    );
}

#[test]
fn a_download_that_timed_out_reads_as_a_timeout() {
    let error = Error::Other(
        anyhow::Error::new(ReleaseDownloadError::TimedOut {
            url: "https://github.com/q0wkp/zap-ng/releases/download/v1/x".into(),
        })
        .context("could not download the SHA-256 of the remote server"),
    );
    assert_eq!(error.user_facing_detail(), UserFacingDetail::TimedOut);
}
