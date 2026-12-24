// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use anyhow::{Context as _, anyhow};
use warpui::App;

use super::*;

fn package() -> Package {
    Component::SshExtension.packages().next().unwrap()
}

fn stored(is_wanted: bool, refusal: Option<Refusal>) -> StoredFile {
    StoredFile {
        tag: "v1.0.0".to_owned(),
        path: "zap-ng.tar.gz".into(),
        size: 48,
        sha256: Some("ab".repeat(32)),
        refusal,
        is_wanted,
    }
}

fn check_of(entry: &Entry) -> Check {
    entry.file.as_ref().unwrap().check
}

#[test]
fn only_a_stored_package_is_updated_by_itself() {
    let mut entry = Entry::new(package());
    assert!(!entry.found(None));
    assert_eq!(entry.state, State::NotDownloaded);

    assert!(!entry.found(Some(stored(true, None))));
    assert_eq!(entry.state, State::Downloaded);
    let file = entry.file.clone().unwrap();
    assert_eq!((file.version(), file.size), ("1.0.0", 48));
    assert_eq!(file.sha256, Some("ab".repeat(32)));

    assert!(entry.found(Some(stored(false, None))));
    assert!(entry.file.is_some());
    // An update that failed is tried again, one the user cancelled is not.
    entry.state = State::Failed(Failure::TimedOut);
    assert!(entry.is_failed_update());
    assert!(entry.found(Some(stored(false, None))));
    assert!(!entry.found(Some(stored(false, None))));
}

#[test]
fn a_refused_file_waits_for_the_user() {
    let mut entry = Entry::new(package());
    let refused = |refusal| Check::Done(Verification::Refused(refusal));
    // Not even begun to be replaced on its own, and no release can make it good.
    assert!(!entry.found(Some(stored(true, Some(Refusal::Damaged)))));
    assert_eq!(entry.state, State::Refused(Refusal::Damaged));
    assert_eq!(check_of(&entry), refused(Refusal::Damaged));
    assert!(!entry.is_worth_a_check());

    // What the release says decides about one that is whole.
    assert!(!entry.found(Some(stored(true, None))));
    assert_eq!(check_of(&entry), Check::NotBegun);
    assert!(entry.is_worth_a_check());
    let unknown = Verification::Unknown(Unknown::NoAnswer);
    for (verification, state) in [
        (Verification::Verified, State::Downloaded),
        (unknown, State::Downloaded),
        (
            Verification::Refused(Refusal::NotAsPublished),
            State::Refused(Refusal::NotAsPublished),
        ),
        (Verification::Verified, State::Downloaded),
    ] {
        entry.compared(&stored(true, None), verification);
        assert_eq!(entry.state, state);
        assert_eq!(check_of(&entry), Check::Done(verification));
        assert_eq!(entry.lacks_an_answer(), verification == unknown);
    }

    // A failed try to replace it stays to be read.
    entry.state = State::Failed(Failure::Network);
    entry.compared(
        &stored(true, None),
        Verification::Refused(Refusal::NotAsPublished),
    );
    assert_eq!(entry.state, State::Failed(Failure::Network));
}

#[test]
fn an_outdated_file_that_is_verified_still_needs_its_update() {
    let mut entry = Entry::new(package());
    entry.found(Some(stored(false, None)));
    entry.compared(&stored(true, None), Verification::Verified);
    assert_eq!(entry.state, State::Outdated);
    assert!(!entry.file.unwrap().is_wanted);
}

#[test]
fn a_failed_first_download_is_left_to_the_user() {
    let mut entry = Entry::new(package());
    entry.state = State::Failed(Failure::TimedOut);
    assert!(!entry.found(None));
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
