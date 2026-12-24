// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use anyhow::{Context as _, anyhow};
use warpui::App;

use super::*;

fn package() -> Package {
    Component::SshExtension.packages().next().unwrap()
}

fn stored(tag: &str) -> StoredPackage {
    StoredPackage {
        tag: tag.to_owned(),
        path: "zap-ng.tar.gz".into(),
        size: 48,
        sha256: String::new(),
    }
}

#[test]
fn only_a_stored_package_is_updated_by_itself() {
    let mut entry = Entry::new(package());
    assert!(!entry.found(OnDisk::Nothing));
    assert_eq!(entry.state, State::NotDownloaded);

    assert!(!entry.found(OnDisk::Usable(stored("v1.0.0"))));
    assert_eq!(
        entry.state,
        State::Downloaded {
            version: "1.0.0".to_owned(),
            size: 48
        }
    );

    assert!(entry.found(OnDisk::Outdated));
    assert!(entry.is_stored);
    // An update that failed is tried again, one the user cancelled is not.
    entry.state = State::Failed(Failure::TimedOut);
    assert!(entry.is_failed_update());
    assert!(entry.found(OnDisk::Outdated));
    assert!(!entry.found(OnDisk::Outdated));
}

#[test]
fn a_failed_first_download_is_left_to_the_user() {
    let mut entry = Entry::new(package());
    entry.state = State::Failed(Failure::TimedOut);
    assert!(!entry.found(OnDisk::Nothing));
    assert_eq!(entry.state, State::Failed(Failure::TimedOut));
    assert!(!entry.is_failed_update());
}

#[test]
fn a_failure_is_told_by_its_cause() {
    let failed = |error: ReleaseDownloadError| {
        Failure::of(&anyhow::Error::from(error).context("could not download the SHA-256"))
    };
    let url = || "https://example.com/file".to_owned();
    assert_eq!(
        failed(ReleaseDownloadError::NotPublished {
            tag: "v1.0.0".to_owned(),
            url: url()
        }),
        Failure::NotPublished
    );
    assert_eq!(
        failed(ReleaseDownloadError::TimedOut { url: url() }),
        Failure::TimedOut
    );
    assert_eq!(
        failed(ReleaseDownloadError::Failed {
            url: url(),
            reason: "refused".to_owned()
        }),
        Failure::Network
    );
    let full = Err::<(), _>(io::Error::other("no space left")).context("can't store it");
    assert_eq!(
        Failure::of(&full.unwrap_err()),
        Failure::Disk("no space left".to_owned())
    );
    assert_eq!(
        Failure::of(&anyhow!("the signature is not valid")),
        Failure::Unverified
    );
}

#[test]
fn removing_a_package_removes_its_files() {
    App::test((), |mut app| async move {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("components");
        let files = root.join("ssh-extension/linux-x86_64/v1.0.0");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("damaged.tar.gz"), "").unwrap();

        let components = app.add_model(|_| AddOnComponents::for_test(root.clone()));
        components.update(&mut app, |components, ctx| {
            components.remove(&package(), ctx);
        });
        for _ in 0..1000 {
            if components.read(&app, |components, _| {
                components.entries[0].state == State::NotDownloaded
            }) {
                break;
            }
            Timer::after(Duration::from_millis(5)).await;
        }
        assert!(!root.exists());
    });
}
