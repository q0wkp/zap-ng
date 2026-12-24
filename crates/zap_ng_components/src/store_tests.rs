// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::test_support::{FakeReleases, contents_of, store};

const OLD: &str = "v1.0.0";
const NEW: &str = "v1.1.0";

fn linux() -> Package {
    Component::SshExtension.packages().next().unwrap()
}

fn mac() -> Package {
    Component::SshExtension.packages().last().unwrap()
}

fn sha256_of(package: &Package, tag: &str) -> String {
    use sha2::{Digest as _, Sha256};
    hex::encode(Sha256::digest(contents_of(package, tag)))
}

async fn verify(store: &Store, releases: &FakeReleases) -> Verification {
    let published = store.published(&linux(), OLD, releases).await;
    store.compare(&linux(), OLD, &published).unwrap().1
}

/// A store that has [`linux`] of [`OLD`], and the releases it came from.
async fn filled_store() -> (TempDir, Store, FakeReleases) {
    let (directory, store) = store();
    let releases = FakeReleases::default().publishing(&linux(), OLD);
    obtain(&store, &linux(), Some(OLD), &releases)
        .await
        .unwrap();
    (directory, store, releases)
}

/// Changes one byte of the stored file of [`linux`].
fn flip_a_byte(store: &Store) {
    let path = store.on_disk(&linux(), Some(OLD)).unwrap().path;
    let mut contents = fs::read(&path).unwrap();
    contents[3] ^= 1;
    fs::write(&path, contents).unwrap();
}

async fn obtain(
    store: &Store,
    package: &Package,
    own_tag: Option<&str>,
    releases: &FakeReleases,
) -> Result<Obtained> {
    store
        .obtain(package, own_tag, Signature::Required, releases, &|_, _| {})
        .await
}

/// The names of everything below `directory`.
fn names_below(directory: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        names.push(entry.file_name().into_string().unwrap());
        names.extend(names_below(&entry.path()));
    }
    names.sort();
    names
}

#[tokio::test]
async fn a_stored_package_is_used_without_the_network() {
    let (_directory, store) = store();
    assert_eq!(store.on_disk(&linux(), Some(OLD)), None);

    let releases = FakeReleases::default().publishing(&linux(), OLD);
    let obtained = obtain(&store, &linux(), Some(OLD), &releases)
        .await
        .unwrap();
    assert!(obtained.is_stored());
    assert_eq!(
        fs::read(&obtained.package.path).unwrap(),
        contents_of(&linux(), OLD)
    );
    assert_eq!(
        store.usable(&linux(), Some(OLD)),
        Some(obtained.package.clone())
    );
    // The other platforms were not asked for.
    assert_eq!(store.on_disk(&mac(), Some(OLD)), None);

    let again = obtain(&store, &linux(), Some(OLD), &FakeReleases::offline())
        .await
        .unwrap();
    assert_eq!(again.package, obtained.package);
}

#[tokio::test]
async fn a_download_reports_its_progress() {
    let (_directory, store) = store();
    let releases = FakeReleases::default().publishing(&linux(), OLD);
    let seen = Mutex::new(Vec::new());
    store
        .obtain(
            &linux(),
            Some(OLD),
            Signature::Required,
            &releases,
            &|received, total| seen.lock().unwrap().push((received, total)),
        )
        .await
        .unwrap();
    let size = contents_of(&linux(), OLD).len() as u64;
    // The file's alone, not those of its SHA-256 and its signature.
    assert_eq!(*seen.lock().unwrap(), [(size, Some(size))]);
}

#[tokio::test]
async fn a_damaged_file_is_not_used_and_is_downloaded_again() {
    let (_directory, store) = store();
    let releases = FakeReleases::default().publishing(&linux(), OLD);
    let stored = obtain(&store, &linux(), Some(OLD), &releases)
        .await
        .unwrap()
        .package;

    for file in ["", ".sha256", ".sha256.asc"] {
        let mut path = stored.path.clone().into_os_string();
        path.push(file);
        fs::write(&path, "damaged").unwrap();
        assert_eq!(store.usable(&linux(), Some(OLD)), None, "{file}");
        let on_disk = store.on_disk(&linux(), Some(OLD)).unwrap();
        assert_eq!(on_disk.refusal, Some(Refusal::Damaged), "{file}");
        assert!(on_disk.is_wanted);
        let error = obtain(&store, &linux(), Some(OLD), &FakeReleases::offline())
            .await
            .unwrap_err();
        assert!(error.downcast_ref::<StoredFileRefused>().is_some());
        let repaired = obtain(&store, &linux(), Some(OLD), &releases)
            .await
            .unwrap();
        assert_eq!(repaired.package, stored);
    }

    // A file put in place of the release's, with a SHA-256 that fits it, lacks the signature.
    use sha2::{Digest as _, Sha256};
    let name = stored.path.file_name().unwrap().to_str().unwrap();
    fs::write(&stored.path, "another").unwrap();
    let mut checksum = stored.path.clone().into_os_string();
    checksum.push(".sha256");
    fs::write(
        &checksum,
        format!("{}  {name}\n", hex::encode(Sha256::digest("another"))),
    )
    .unwrap();
    assert_eq!(store.usable(&linux(), Some(OLD)), None);
}

#[tokio::test]
async fn a_download_that_fails_the_check_leaves_nothing() {
    let (directory, store) = store();
    let another_file = FakeReleases::default()
        .publishing(&linux(), OLD)
        .replacing(&linux(), OLD);
    let error = obtain(&store, &linux(), Some(OLD), &another_file)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("SHA-256 mismatch"), "{error:#}");

    let another_key = FakeReleases::default().publishing_signed_with_another_key(&linux(), OLD);
    let error = obtain(&store, &linux(), Some(OLD), &another_key)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("signature"), "{error:#}");
    // Refused before the file itself was downloaded.
    assert_eq!(another_key.downloads().len(), 2);

    assert_eq!(names_below(directory.path()), Vec::<String>::new());
}

#[tokio::test]
async fn after_an_update_only_what_was_stored_is_downloaded_again() {
    let (_directory, store) = store();
    let releases = FakeReleases::default().publishing(&linux(), OLD);
    obtain(&store, &linux(), Some(OLD), &releases)
        .await
        .unwrap();

    // The app is of the new version now.
    let on_disk = store.on_disk(&linux(), Some(NEW)).unwrap();
    assert_eq!((on_disk.tag.as_str(), on_disk.is_wanted), (OLD, false));
    assert_eq!(on_disk.sha256, Some(sha256_of(&linux(), OLD)));
    assert_eq!(on_disk.usable(), None);
    assert_eq!(store.on_disk(&mac(), Some(NEW)), None);

    // The old one stays for as long as the new one can't be had.
    assert!(
        obtain(&store, &linux(), Some(NEW), &FakeReleases::offline())
            .await
            .is_err()
    );
    assert!(store.verified(&linux(), OLD).is_some());

    let releases = releases.publishing(&linux(), NEW);
    let updated = obtain(&store, &linux(), Some(NEW), &releases)
        .await
        .unwrap();
    assert_eq!(updated.package.tag, NEW);
    assert_eq!(store.stored_tags(&linux()), [NEW]);
}

#[tokio::test]
async fn removing_a_package_leaves_the_others_and_the_last_one_leaves_nothing() {
    let (directory, store) = store();
    let releases = FakeReleases::default()
        .publishing(&linux(), OLD)
        .publishing(&mac(), OLD);
    for package in [linux(), mac()] {
        obtain(&store, &package, Some(OLD), &releases)
            .await
            .unwrap();
    }

    store.remove(&linux()).unwrap();
    assert_eq!(store.on_disk(&linux(), Some(OLD)), None);
    assert!(store.usable(&mac(), Some(OLD)).is_some());

    store.remove(&mac()).unwrap();
    assert_eq!(names_below(directory.path()), Vec::<String>::new());
    // Nothing is there to remove.
    store.remove(&mac()).unwrap();
}

#[tokio::test]
async fn a_build_without_a_release_of_its_own_takes_the_newest() {
    let releases = FakeReleases::default()
        .publishing(&linux(), OLD)
        .publishing(&linux(), NEW);
    for own_tag in [None, Some("v99999")] {
        let (_directory, store) = store();
        let obtained = obtain(&store, &linux(), own_tag, &releases).await.unwrap();
        assert_eq!(obtained.package.tag, NEW);
        assert!(obtained.is_stored());
    }

    // Without the network, a build made from no release takes what is stored.
    let (_directory, store) = store();
    obtain(&store, &linux(), Some(OLD), &releases)
        .await
        .unwrap();
    let obtained = obtain(&store, &linux(), None, &FakeReleases::offline())
        .await
        .unwrap();
    assert_eq!(obtained.package.tag, OLD);
}

#[tokio::test]
async fn a_newest_release_signed_with_another_key_is_used_once_and_not_stored() {
    let (directory, store) = store();
    let releases = FakeReleases::default().publishing_signed_with_another_key(&linux(), NEW);
    let obtained = store
        .obtain(&linux(), None, Signature::Optional, &releases, &|_, _| {})
        .await
        .unwrap();
    assert!(!obtained.is_stored());
    assert!(obtained.package.path.is_file());
    assert_eq!(store.on_disk(&linux(), None), None);
    drop(obtained);
    assert_eq!(names_below(directory.path()), Vec::<String>::new());
}

#[tokio::test]
async fn a_cancelled_download_leaves_nothing() {
    struct Stalled(FakeReleases);
    impl ReleaseFiles for Stalled {
        async fn download(&self, url: &str, path: &Path, progress: OnProgress<'_>) -> Result<()> {
            self.0.download(url, path, progress).await?;
            if path.extension().is_some_and(|extension| extension == "gz") {
                std::future::pending::<()>().await;
            }
            Ok(())
        }

        async fn newest_tag(&self) -> Result<String> {
            self.0.newest_tag().await
        }
    }

    let (directory, store) = store();
    let releases = Stalled(FakeReleases::default().publishing(&linux(), OLD));
    let package = linux();
    let mut download = Box::pin(store.obtain(
        &package,
        Some(OLD),
        Signature::Required,
        &releases,
        &|_, _| {},
    ));
    assert!(futures::poll!(&mut download).is_pending());
    assert!(!names_below(directory.path()).is_empty());
    drop(download);
    assert_eq!(names_below(directory.path()), Vec::<String>::new());
}

#[test]
fn only_abandoned_downloads_are_removed() {
    let (_directory, store) = store();
    let running = store.partial_download().unwrap();
    let mut interrupted = store.partial_download().unwrap();
    let abandoned = interrupted.directory.take().unwrap().keep();
    fs::File::open(&abandoned)
        .unwrap()
        .set_modified(SystemTime::now() - 2 * ABANDONED_AFTER)
        .unwrap();
    store.remove_abandoned_downloads();
    assert!(running.path().is_dir());
    assert!(!abandoned.exists());
}

#[test]
fn a_file_that_is_no_version_does_not_count_as_stored() {
    let (_directory, store) = store();
    let directory = store.package_directory(&linux());
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join(".DS_Store"), "").unwrap();
    assert_eq!(store.on_disk(&linux(), Some(OLD)), None);
}

#[test]
fn a_tag_that_could_lead_out_of_the_store_is_refused() {
    for tag in ["v2026.12.14.1", "v1.0.0-rc.1"] {
        assert!(is_version_tag(tag), "{tag}");
    }
    for tag in ["", "v", "..", "v..", "1.0.0", "v1/..", "latest"] {
        assert!(!is_version_tag(tag), "{tag}");
    }
}

#[tokio::test]
async fn a_stored_file_is_verified_against_its_release() {
    let (_directory, store, releases) = filled_store().await;
    assert_eq!(verify(&store, &releases).await, Verification::Verified);
    let on_disk = store.on_disk(&linux(), Some(OLD)).unwrap();
    assert_eq!(on_disk.sha256, Some(sha256_of(&linux(), OLD)));

    // Without an answer, or with the release's files gone, it stays of use.
    let gone = FakeReleases::default();
    for (releases, unknown) in [
        (&FakeReleases::offline(), Unknown::NoAnswer),
        (&gone, Unknown::NoLongerPublished),
    ] {
        assert_eq!(
            verify(&store, releases).await,
            Verification::Unknown(unknown)
        );
        assert!(store.usable(&linux(), Some(OLD)).is_some());
    }
}

#[tokio::test]
async fn one_flipped_byte_is_refused_with_and_without_the_network() {
    let (_directory, store, releases) = filled_store().await;
    flip_a_byte(&store);
    for releases in [&releases, &FakeReleases::offline()] {
        assert_eq!(
            verify(&store, releases).await,
            Verification::Refused(Refusal::Damaged)
        );
    }
    // What is shown is the hash of the bytes that are there.
    let on_disk = store.on_disk(&linux(), Some(OLD)).unwrap();
    assert_ne!(on_disk.sha256, Some(sha256_of(&linux(), OLD)));
    assert!(on_disk.sha256.is_some());
    assert!(store.usable(&linux(), Some(OLD)).is_none());
}

#[tokio::test]
async fn a_swapped_stored_hash_is_refused_with_and_without_the_network() {
    let (_directory, store, releases) = filled_store().await;
    flip_a_byte(&store);
    let on_disk = store.on_disk(&linux(), Some(OLD)).unwrap();
    // One that fits the changed file.
    let mut checksum = on_disk.path.clone().into_os_string();
    checksum.push(".sha256");
    let name = on_disk.path.file_name().unwrap().to_str().unwrap();
    fs::write(checksum, format!("{}  {name}\n", on_disk.sha256.unwrap())).unwrap();
    for releases in [&releases, &FakeReleases::offline()] {
        assert_eq!(
            verify(&store, releases).await,
            Verification::Refused(Refusal::Damaged)
        );
    }
}

#[tokio::test]
async fn a_file_its_release_does_not_vouch_for_stays_refused_until_it_does() {
    let (_directory, store, releases) = filled_store().await;
    let other = || FakeReleases::default().publishing_another(&linux(), OLD);
    let badly_signed = || FakeReleases::default().publishing_signed_with_another_key(&linux(), OLD);
    let unsigned = || {
        FakeReleases::default()
            .publishing(&linux(), OLD)
            .without(&linux(), OLD, ".asc")
    };
    for (published, refusal) in [
        (other(), Refusal::NotAsPublished),
        (badly_signed(), Refusal::PublishedUnsigned),
        (unsigned(), Refusal::PublishedUnsigned),
    ] {
        let refused = Verification::Refused(refusal);
        assert_eq!(verify(&store, &published).await, refused);
        // Losing the network afterwards does not make it good again.
        let offline = FakeReleases::offline();
        assert_eq!(verify(&store, &offline).await, refused);
        assert!(store.usable(&linux(), Some(OLD)).is_none());
        let error = obtain(&store, &linux(), Some(OLD), &offline)
            .await
            .unwrap_err();
        assert!(error.downcast_ref::<StoredFileRefused>().is_some());

        assert_eq!(verify(&store, &releases).await, Verification::Verified);
        assert!(store.usable(&linux(), Some(OLD)).is_some());
    }
}

#[tokio::test]
async fn a_file_published_anew_takes_the_place_of_the_stored_one() {
    let (_directory, store, _) = filled_store().await;
    let releases = FakeReleases::default().publishing_another(&linux(), OLD);
    let obtained = obtain(&store, &linux(), Some(OLD), &releases)
        .await
        .unwrap();
    assert_eq!(fs::read(&obtained.package.path).unwrap(), b"another");
    assert_eq!(verify(&store, &releases).await, Verification::Verified);
}

#[tokio::test]
async fn a_refused_file_is_not_replaced_by_an_unsigned_one() {
    let (_directory, store, _) = filled_store().await;
    let releases = FakeReleases::default().publishing_signed_with_another_key(&linux(), OLD);
    let error = store
        .obtain(&linux(), None, Signature::Optional, &releases, &|_, _| {})
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<StoredFileRefused>().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_release_that_never_answers_does_not_hold_up_a_stored_file() {
    let (_directory, store, _) = filled_store().await;
    let begun = tokio::time::Instant::now();
    let obtained = obtain(&store, &linux(), Some(OLD), &FakeReleases::silent())
        .await
        .unwrap();
    assert!(obtained.is_stored());
    assert_eq!(begun.elapsed().as_secs(), ANSWER_WITHIN.as_secs());
}
