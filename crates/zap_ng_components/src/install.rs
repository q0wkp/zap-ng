// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Installing the SSH extension on a host. The host downloads it itself where it can; where it
//! can't, this computer sends the file it has stored, or downloads it first.
//!
//! The host can check a download against a SHA-256 but not a signature, so a build made from a
//! release checks its release's signature here and hands over the SHA-256: that of the stored
//! file, which needs no network, else the one the release publishes. Without a valid signature
//! nothing is installed. A stored file that is not what its release publishes is never sent: the
//! host's own download and a new one here are what is left then.

use std::future::Future;
use std::time::Duration;

use remote_server::setup;
use remote_server::transport::{Error, InstallOutcome, InstallSource, StoredFileRefused};

use crate::{Package, ReleaseFiles, Signature, Store, StoredFile, StoredPackage};

/// The host the extension is installed on.
pub trait Host: Sync {
    /// Has the host download and install the extension of the release `tag`, or of the newest
    /// release, checked against `sha256` where that is known.
    fn download(
        &self,
        tag: Option<&str>,
        sha256: Option<&str>,
        network_timeout: Duration,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Sends the host `package`, which the host checks against its SHA-256 where it can, and
    /// installs it.
    fn send(&self, package: &StoredPackage) -> impl Future<Output = Result<(), Error>> + Send;

    /// Whether the host has the extension of another version.
    fn has_another_version(&self) -> impl Future<Output = bool> + Send;
}

/// Installs `package` on `host` for a build made from the release `own_tag`, or from none.
///
/// A build whose version was never published (one made for testing) and a build made from no
/// release install the newest release's: an older extension serves a newer client, which does
/// without what the extension lacks.
pub async fn install(
    host: &impl Host,
    package: &Package,
    own_tag: Option<&str>,
    store: &Store,
    files: &impl ReleaseFiles,
) -> InstallOutcome {
    let on_disk = store.on_disk(package, own_tag);
    let is_refused = on_disk
        .as_ref()
        .is_some_and(|file| file.is_wanted && file.refusal.is_some());
    // Why nothing was sent, if there was something to send.
    let explained = |error: anyhow::Error| {
        Error::Other(
            if is_refused && error.downcast_ref::<StoredFileRefused>().is_none() {
                error.context(StoredFileRefused)
            } else {
                error
            },
        )
    };
    let stored = on_disk.and_then(StoredFile::usable);
    let (tag, sha256) = match (own_tag, &stored) {
        (Some(tag), Some(stored)) => (Some(tag), Some(stored.sha256.clone())),
        (Some(tag), None) => {
            let published = store.published_sha256(package, tag, files).await;
            match published.map_err(explained) {
                Ok(sha256) => (Some(tag), Some(sha256)),
                // The version on the host is used instead, rather than the newest release's
                // downloaded.
                Err(error)
                    if error.is_release_not_published() && host.has_another_version().await =>
                {
                    return failed(None, error);
                }
                Err(error) if error.is_release_not_published() => {
                    log::info!(
                        "ZapNG {tag} published no SSH extension for this host; installing the \
                         newest release's"
                    );
                    (None, None)
                }
                // Before either way of installing was tried.
                Err(error) => return failed(None, error),
            }
        }
        (None, _) => (None, None),
    };

    let network_timeout = if stored.is_some() {
        setup::NETWORK_TIMEOUT_WITH_STORED_TARBALL
    } else {
        setup::NETWORK_TIMEOUT
    };
    let host_error = match host.download(tag, sha256.as_deref(), network_timeout).await {
        Ok(()) => {
            return InstallOutcome {
                source: Some(InstallSource::Server),
                result: Ok(()),
            };
        }
        Err(error) => error,
    };
    if !sending_may_help(&host_error) {
        return failed(Some(InstallSource::Server), host_error);
    }
    log::warn!("The host could not download the SSH extension; sending it: {host_error:#}");

    let result = async {
        // Compares a stored file with its release once more, right before it is sent.
        let obtained = store
            .obtain(package, tag, Signature::Optional, files, &|_, _| {})
            .await
            .map_err(explained)?;
        host.send(&obtained.package).await
    }
    .await;
    InstallOutcome {
        source: Some(InstallSource::Client),
        result,
    }
}

fn failed(source: Option<InstallSource>, error: Error) -> InstallOutcome {
    InstallOutcome {
        source,
        result: Err(error),
    }
}

/// The install script exits with 2 on a system the extension does not run on.
fn sending_may_help(error: &Error) -> bool {
    !matches!(error, Error::ScriptFailed { exit_code: 2, .. })
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
