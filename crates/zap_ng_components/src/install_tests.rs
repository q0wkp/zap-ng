// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;
use std::sync::Mutex;

use remote_server::setup::{RemoteArch, RemoteOs, RemotePlatform};
use remote_server::transport::UserFacingDetail;

use super::*;
use crate::test_support::{FakeReleases, contents_of, store};

const OWN: &str = "v1.1.0";
const OTHER: &str = "v1.0.0";

/// A host, with what was asked of it.
#[derive(Default)]
struct FakeHost {
    /// The exit code its download ends with, 0 for one that works.
    download_exit_code: i32,
    has_another_version: bool,
    /// Changed while the host is busy with its own download.
    tampered_meanwhile: Option<PathBuf>,
    calls: Mutex<Vec<Call>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Download {
        tag: Option<String>,
        has_sha256: bool,
        network_timeout: Duration,
    },
    Send {
        tag: String,
        contents: Vec<u8>,
    },
}

impl FakeHost {
    fn online() -> Self {
        Self::default()
    }

    fn offline() -> Self {
        Self {
            download_exit_code: 28,
            ..Self::default()
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl Host for FakeHost {
    async fn download(
        &self,
        tag: Option<&str>,
        sha256: Option<&str>,
        network_timeout: Duration,
    ) -> Result<(), Error> {
        self.calls.lock().unwrap().push(Call::Download {
            tag: tag.map(str::to_owned),
            has_sha256: sha256.is_some(),
            network_timeout,
        });
        if let Some(path) = &self.tampered_meanwhile {
            std::fs::write(path, "tampered").unwrap();
        }
        match self.download_exit_code {
            0 => Ok(()),
            exit_code => Err(Error::ScriptFailed {
                exit_code,
                stderr: String::new(),
            }),
        }
    }

    async fn send(&self, package: &StoredPackage) -> Result<(), Error> {
        self.calls.lock().unwrap().push(Call::Send {
            tag: package.tag.clone(),
            contents: std::fs::read(&package.path).unwrap(),
        });
        Ok(())
    }

    async fn has_another_version(&self) -> bool {
        self.has_another_version
    }
}

fn package() -> Package {
    Package::ssh_extension(RemotePlatform {
        os: RemoteOs::Linux,
        arch: RemoteArch::Aarch64,
    })
}

fn own_download(network_timeout: Duration) -> Call {
    Call::Download {
        tag: Some(OWN.to_owned()),
        has_sha256: true,
        network_timeout,
    }
}

fn sent(tag: &str) -> Call {
    Call::Send {
        tag: tag.to_owned(),
        contents: contents_of(&package(), tag),
    }
}

async fn fill(store: &Store, tag: &str) {
    let releases = FakeReleases::default().publishing(&package(), tag);
    store
        .obtain(
            &package(),
            Some(tag),
            Signature::Required,
            &releases,
            &|_, _| {},
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_host_with_network_downloads_it_itself() {
    let (_directory, store) = store();
    let host = FakeHost::online();
    let releases = FakeReleases::default().publishing(&package(), OWN);
    let outcome = install(&host, &package(), Some(OWN), &store, &releases).await;
    assert!(outcome.result.is_ok());
    assert!(matches!(outcome.source, Some(InstallSource::Server)));
    assert_eq!(host.calls(), [own_download(setup::NETWORK_TIMEOUT)]);
    // Nothing was downloaded here but the SHA-256 and its signature, and nothing is stored.
    assert_eq!(releases.downloads().len(), 2);
    assert_eq!(store.usable(&package(), Some(OWN)), None);
}

#[tokio::test]
async fn the_stored_one_is_sent_with_both_ends_offline() {
    let (_directory, store) = store();
    fill(&store, OWN).await;
    let host = FakeHost::offline();
    let outcome = install(
        &host,
        &package(),
        Some(OWN),
        &store,
        &FakeReleases::offline(),
    )
    .await;
    assert!(outcome.result.is_ok());
    assert!(matches!(outcome.source, Some(InstallSource::Client)));
    assert_eq!(
        host.calls(),
        [
            own_download(setup::NETWORK_TIMEOUT_WITH_STORED_TARBALL),
            sent(OWN)
        ]
    );
}

#[tokio::test]
async fn without_a_stored_one_it_is_downloaded_here_and_sent() {
    let (_directory, store) = store();
    let host = FakeHost::offline();
    let releases = FakeReleases::default().publishing(&package(), OWN);
    let outcome = install(&host, &package(), Some(OWN), &store, &releases).await;
    assert!(outcome.result.is_ok());
    assert_eq!(
        host.calls(),
        [own_download(setup::NETWORK_TIMEOUT), sent(OWN)]
    );
    // The next host gets it from the store.
    assert!(store.usable(&package(), Some(OWN)).is_some());
}

#[tokio::test]
async fn a_damaged_or_outdated_one_is_never_sent() {
    let (_directory, store) = store();
    fill(&store, OWN).await;
    let stored = store.usable(&package(), Some(OWN)).unwrap();
    std::fs::write(&stored.path, "damaged").unwrap();
    let host = FakeHost::offline();
    let offline = FakeReleases::offline();
    let outcome = install(&host, &package(), Some(OWN), &store, &offline).await;
    assert_eq!(why(outcome), UserFacingDetail::StoredFileRefused);
    assert_eq!(host.calls(), []);

    fill(&store, OTHER).await;
    let outcome = install(&host, &package(), Some(OWN), &store, &offline).await;
    assert!(outcome.result.is_err());
    assert_eq!(host.calls(), []);

    // Once this computer is online, the whole one is.
    let releases = FakeReleases::default().publishing(&package(), OWN);
    let outcome = install(&host, &package(), Some(OWN), &store, &releases).await;
    assert!(outcome.result.is_ok());
    assert_eq!(host.calls().last(), Some(&sent(OWN)));
}

/// What the user is told of an install that failed.
fn why(outcome: InstallOutcome) -> UserFacingDetail {
    outcome.result.unwrap_err().user_facing_detail()
}

#[tokio::test]
async fn a_host_with_network_does_without_a_refused_one() {
    let (_directory, store) = store();
    fill(&store, OWN).await;
    let stored = store.usable(&package(), Some(OWN)).unwrap();
    std::fs::write(&stored.path, "tampered").unwrap();
    let host = FakeHost::online();
    let releases = FakeReleases::default().publishing(&package(), OWN);
    let outcome = install(&host, &package(), Some(OWN), &store, &releases).await;
    assert!(outcome.result.is_ok());
    assert_eq!(host.calls(), [own_download(setup::NETWORK_TIMEOUT)]);
}

#[tokio::test]
async fn one_tampered_with_after_the_first_look_is_refused_at_the_send() {
    for (releases, is_sent) in [
        (FakeReleases::offline(), false),
        (FakeReleases::default().publishing(&package(), OWN), true),
    ] {
        let (_directory, store) = store();
        fill(&store, OWN).await;
        let host = FakeHost {
            tampered_meanwhile: Some(store.usable(&package(), Some(OWN)).unwrap().path),
            ..FakeHost::offline()
        };
        let outcome = install(&host, &package(), Some(OWN), &store, &releases).await;
        let download = own_download(setup::NETWORK_TIMEOUT_WITH_STORED_TARBALL);
        if is_sent {
            // The release's own, downloaded in its place.
            assert!(outcome.result.is_ok());
            assert_eq!(host.calls(), [download, sent(OWN)]);
        } else {
            assert_eq!(why(outcome), UserFacingDetail::StoredFileRefused);
            assert_eq!(host.calls(), [download]);
        }
    }
}

#[tokio::test]
async fn one_its_release_no_longer_vouches_for_is_refused_at_the_send() {
    let (_directory, store) = store();
    fill(&store, OWN).await;
    let host = FakeHost::offline();
    let releases = FakeReleases::default().publishing_signed_with_another_key(&package(), OWN);
    let outcome = install(&host, &package(), Some(OWN), &store, &releases).await;
    assert_eq!(why(outcome), UserFacingDetail::StoredFileRefused);
    // Nor later, when the release can't be asked.
    let outcome = install(
        &host,
        &package(),
        Some(OWN),
        &store,
        &FakeReleases::offline(),
    )
    .await;
    assert_eq!(why(outcome), UserFacingDetail::StoredFileRefused);
    assert!(
        host.calls()
            .iter()
            .all(|call| !matches!(call, Call::Send { .. }))
    );
}

#[tokio::test]
async fn nothing_is_sent_to_a_system_it_does_not_run_on() {
    let (_directory, store) = store();
    fill(&store, OWN).await;
    let host = FakeHost {
        download_exit_code: 2,
        ..FakeHost::default()
    };
    let outcome = install(
        &host,
        &package(),
        Some(OWN),
        &store,
        &FakeReleases::offline(),
    )
    .await;
    assert!(outcome.result.is_err());
    assert_eq!(host.calls().len(), 1);
}

#[tokio::test]
async fn a_version_never_published_installs_the_newest_release() {
    let releases = FakeReleases::default().publishing(&package(), OTHER);
    let newest = Call::Download {
        tag: None,
        has_sha256: false,
        network_timeout: setup::NETWORK_TIMEOUT,
    };
    for own_tag in [Some("v99999"), None] {
        let (_directory, store) = store();
        let host = FakeHost::offline();
        let outcome = install(&host, &package(), own_tag, &store, &releases).await;
        assert!(outcome.result.is_ok());
        assert_eq!(host.calls(), [newest.clone(), sent(OTHER)]);
    }

    // Unless the host has a version already, which is used as it is.
    let (_directory, store) = store();
    let host = FakeHost {
        has_another_version: true,
        ..FakeHost::offline()
    };
    let outcome = install(&host, &package(), Some("v99999"), &store, &releases).await;
    assert!(outcome.result.unwrap_err().is_release_not_published());
    assert_eq!(host.calls(), []);
}
