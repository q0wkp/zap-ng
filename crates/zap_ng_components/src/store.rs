// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Where the downloaded components lie on this computer.
//!
//! `<root>/<component>/<os>-<arch>/<tag>/` holds what a release published for that platform,
//! under the release's own file names: the component's file, its SHA-256 and the signature of
//! that. The three are enough to check the file at any time without the network. Each time it is
//! about to be used it is also compared with what the release publishes now
//! ([`crate::verification`]). A download is put together in `<root>/.partial` and moved into its
//! place whole, once it passed its check.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};
use std::{fs, io};

use anyhow::{Context as _, Result, bail};
use remote_server::setup;
use remote_server::transport::StoredFileRefused;
use tempfile::TempDir;

use crate::releases::{OnProgress, ReleaseFiles, is_not_published};
use crate::verification::{Published, Refusal, Unknown, Verification};
use crate::{Component, Package};

const PARTIAL_DIRECTORY_NAME: &str = ".partial";

/// Beside a file that its release was found not to vouch for, with the reason in a word.
const REFUSED_FILE_NAME: &str = "refused";

/// How long a stored file that is to be used waits for what its release says of it.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

/// What a download left behind when ZapNG was killed is this old before it is removed: a
/// younger one may belong to another ZapNG that is still at it.
const ABANDONED_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Held while a directory that others may just be making is removed for being empty.
static TIDYING: Mutex<()> = Mutex::new(());

/// The components on this computer.
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
    /// The Ed25519 key, in base64, that releases are signed with.
    signing_key: String,
}

/// A component's file that passed the check of its signature and its SHA-256.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredPackage {
    /// The release it comes from.
    pub tag: String,
    pub path: PathBuf,
    pub size: u64,
    pub sha256: String,
}

/// A stored file as it is on disk now, of use or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredFile {
    /// The release it was downloaded from.
    pub tag: String,
    pub path: PathBuf,
    pub size: u64,
    /// Of the bytes on disk; `None` when they can't be read.
    pub sha256: Option<String>,
    /// Why it is not used, as far as this computer knows without the network.
    pub refusal: Option<Refusal>,
    /// Whether it is of the version of the build that asks.
    pub is_wanted: bool,
}

impl StoredFile {
    /// The file, if it is of use to the build that asked.
    pub fn usable(self) -> Option<StoredPackage> {
        match self {
            Self {
                tag,
                path,
                size,
                sha256: Some(sha256),
                refusal: None,
                is_wanted: true,
            } => Some(StoredPackage {
                tag,
                path,
                size,
                sha256,
            }),
            _ => None,
        }
    }
}

impl From<StoredPackage> for StoredFile {
    fn from(package: StoredPackage) -> Self {
        Self {
            tag: package.tag,
            path: package.path,
            size: package.size,
            sha256: Some(package.sha256),
            refusal: None,
            is_wanted: true,
        }
    }
}

/// Whether a file is used without a valid signature of its release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signature {
    Required,
    /// The newest release, which a build installs when its own has nothing, may be signed with
    /// another key than the one the build knows. Its SHA-256 is then taken as published, and
    /// the file is used once and not stored.
    Optional,
}

/// A checked file, stored or for this one use.
#[derive(Debug)]
pub struct Obtained {
    pub package: StoredPackage,
    /// Removes a file that is not stored once it was used.
    temporary: Option<PartialDownload>,
}

impl Obtained {
    fn stored(package: StoredPackage) -> Self {
        Self {
            package,
            temporary: None,
        }
    }

    pub fn is_stored(&self) -> bool {
        self.temporary.is_none()
    }
}

impl Store {
    /// The store in the directory `root`, which need not exist.
    pub fn new(root: PathBuf) -> Self {
        Self::with_signing_key(root, setup::release_signing_public_key().to_owned())
    }

    pub(crate) fn with_signing_key(root: PathBuf, signing_key: String) -> Self {
        Self { root, signing_key }
    }

    fn component_directory(&self, component: Component) -> PathBuf {
        self.root.join(component.directory_name())
    }

    fn package_directory(&self, package: &Package) -> PathBuf {
        let platform = &package.platform;
        self.component_directory(package.component).join(format!(
            "{}-{}",
            platform.os.as_str(),
            platform.arch.as_str()
        ))
    }

    /// The tags `package` is stored of, the last one stored first.
    fn stored_tags(&self, package: &Package) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.package_directory(package)) else {
            return Vec::new();
        };
        let mut tags: Vec<(SystemTime, String)> = entries
            .flatten()
            .filter_map(|entry| {
                // What a file manager leaves in a directory is no version.
                let data = entry.metadata().ok().filter(|data| data.is_dir())?;
                Some((data.modified().ok()?, entry.file_name().into_string().ok()?))
            })
            .collect();
        tags.sort_by(|a, b| b.cmp(a));
        tags.into_iter().map(|(_, tag)| tag).collect()
    }

    /// The stored file of `package` from the release `tag`, hashed now.
    fn inspect(&self, package: &Package, tag: &str) -> Option<StoredFile> {
        let directory = self.package_directory(package).join(tag);
        if !directory.is_dir() {
            return None;
        }
        let url = package.download_url(tag);
        let files = Files::in_directory(&directory, &url);
        let sha256 = setup::sha256_of_file(&files.package)
            .inspect_err(|error| log::warn!("Can't read {}: {error}", files.package.display()))
            .ok();
        let refusal = match (&sha256, self.stored_sha256(&files, &url)) {
            (Some(sha256), Ok(signed)) if *sha256 == signed => {
                match fs::read_to_string(directory.join(REFUSED_FILE_NAME)) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                    // One that can't be read is there all the same.
                    word => Some(Refusal::from_word(&word.unwrap_or_default())),
                }
            }
            (_, signed) => {
                log::warn!("{} is not what was signed: {signed:?}", directory.display());
                Some(Refusal::Damaged)
            }
        };
        Some(StoredFile {
            tag: tag.to_owned(),
            size: fs::metadata(&files.package).map_or(0, |data| data.len()),
            path: files.package,
            sha256,
            refusal,
            is_wanted: true,
        })
    }

    /// The signed SHA-256 that was stored with a file.
    fn stored_sha256(&self, files: &Files, url: &str) -> Result<String> {
        setup::sha256_signed_with(
            &self.signing_key,
            &fs::read_to_string(&files.checksum)?,
            &fs::read_to_string(&files.signature)?,
            url,
        )
    }

    /// The stored file of `package` from the release `tag`, unless this computer knows that it
    /// is not the release's.
    pub fn verified(&self, package: &Package, tag: &str) -> Option<StoredPackage> {
        self.inspect(package, tag)?.usable()
    }

    /// The stored file a build made from the release `own_tag` can use, or the last one stored
    /// for a build made from no release.
    pub fn usable(&self, package: &Package, own_tag: Option<&str>) -> Option<StoredPackage> {
        self.on_disk(package, own_tag)?.usable()
    }

    /// The stored file of `package` that matters to a build made from the release `own_tag`, or
    /// from none: the one it uses, else the one that is in its place.
    pub fn on_disk(&self, package: &Package, own_tag: Option<&str>) -> Option<StoredFile> {
        if let Some(tag) = own_tag
            && let Some(own) = self.inspect(package, tag)
        {
            return Some(own);
        }
        let mut first = None;
        for tag in self.stored_tags(package) {
            let Some(mut file) = self.inspect(package, &tag) else {
                continue;
            };
            file.is_wanted = own_tag.is_none();
            if own_tag.is_some() || file.refusal.is_none() {
                return Some(file);
            }
            first.get_or_insert(file);
        }
        first
    }

    /// What the release `tag` publishes as the SHA-256 of `package` now.
    pub async fn published(
        &self,
        package: &Package,
        tag: &str,
        files: &impl ReleaseFiles,
    ) -> Published {
        Published::of(self.published_sha256(package, tag, files).await)
    }

    /// Compares the stored file of `package` from the release `tag`, as it is on disk now, with
    /// what the release publishes. A file that is not the release's is refused from then on.
    pub fn compare(
        &self,
        package: &Package,
        tag: &str,
        published: &Published,
    ) -> Option<(StoredFile, Verification)> {
        let mut file = self.inspect(package, tag)?;
        if file.refusal == Some(Refusal::Damaged) {
            return Some((file, Verification::Refused(Refusal::Damaged)));
        }
        file.refusal = match published {
            Published::Sha256(sha256) if file.sha256.as_ref() == Some(sha256) => None,
            Published::Sha256(_) => Some(Refusal::NotAsPublished),
            Published::Unsigned => Some(Refusal::PublishedUnsigned),
            Published::Unknown(_) => file.refusal,
        };
        let marker = self
            .package_directory(package)
            .join(tag)
            .join(REFUSED_FILE_NAME);
        let kept = match file.refusal {
            Some(refusal) => fs::write(&marker, refusal.as_word()),
            None => match fs::remove_file(&marker) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        };
        if let Err(error) = kept {
            log::warn!("Can't write {}: {error}", marker.display());
        }
        let verification = match (file.refusal, published) {
            (Some(refusal), _) => Verification::Refused(refusal),
            (None, Published::Unknown(unknown)) => Verification::Unknown(*unknown),
            (None, _) => Verification::Verified,
        };
        Some((file, verification))
    }

    /// The stored file of `package` from the release `tag` for a use right now: compared with
    /// what the release publishes, or, when that takes too long to come, with the signed SHA-256
    /// stored with it.
    async fn checked_for_use(
        &self,
        package: &Package,
        tag: &str,
        files: &impl ReleaseFiles,
    ) -> Option<Result<StoredPackage, Refusal>> {
        // One that is damaged needs no answer.
        if self.inspect(package, tag)?.refusal == Some(Refusal::Damaged) {
            return Some(Err(Refusal::Damaged));
        }
        let published =
            tokio::time::timeout(ANSWER_WITHIN, self.published(package, tag, files)).await;
        let published = published.unwrap_or(Published::Unknown(Unknown::NoAnswer));
        let (file, verification) = self.compare(package, tag, &published)?;
        Some(match verification {
            Verification::Refused(refusal) => Err(refusal),
            Verification::Verified | Verification::Unknown(_) => {
                file.usable().ok_or(Refusal::Damaged)
            }
        })
    }

    /// The SHA-256 that the release `tag` signed for `package`, without downloading the package.
    pub async fn published_sha256(
        &self,
        package: &Package,
        tag: &str,
        files: &impl ReleaseFiles,
    ) -> Result<String> {
        let partial = self.partial_download()?;
        let url = package.download_url(tag);
        let paths = Files::in_directory(partial.path(), &url);
        self.download_signed_sha256(&url, &paths, files).await
    }

    /// `package` for a build made from the release `own_tag`: from that release or, for a build
    /// made from none or whose release has no such file, from the newest one. What is stored
    /// already is used once it was compared with what the release publishes, anything else is
    /// downloaded, stored and takes the place of what was stored before. When a stored file was
    /// refused and no other could be had, the error has the context [`StoredFileRefused`].
    pub async fn obtain(
        &self,
        package: &Package,
        own_tag: Option<&str>,
        newest_signature: Signature,
        files: &impl ReleaseFiles,
        on_progress: OnProgress<'_>,
    ) -> Result<Obtained> {
        if let Some(tag) = own_tag {
            let own = self
                .obtain_release(package, tag, Signature::Required, files, on_progress)
                .await;
            match own {
                Err(error) if is_not_published(&error) => {
                    log::info!("ZapNG {tag} published no {package:?}; taking the newest release's");
                }
                own => return own,
            }
        }
        let newest = match files.newest_tag().await {
            // It names a directory of the store.
            Ok(newest) if is_version_tag(&newest) => newest,
            Ok(other) => bail!("the newest release has the unexpected tag {other}"),
            Err(error) => {
                let Some(stored) = self.on_disk(package, None) else {
                    return Err(error);
                };
                return match self.checked_for_use(package, &stored.tag, files).await {
                    Some(Ok(stored)) => Ok(Obtained::stored(stored)),
                    Some(Err(_)) => Err(error.context(StoredFileRefused)),
                    None => Err(error),
                };
            }
        };
        self.obtain_release(package, &newest, newest_signature, files, on_progress)
            .await
    }

    async fn obtain_release(
        &self,
        package: &Package,
        tag: &str,
        signature: Signature,
        files: &impl ReleaseFiles,
        on_progress: OnProgress<'_>,
    ) -> Result<Obtained> {
        let stored = match self.checked_for_use(package, tag, files).await {
            Some(Ok(stored)) => stored,
            unusable => {
                // What takes the place of a refused file has to be better than that.
                let signature = match unusable {
                    Some(_) => Signature::Required,
                    None => signature,
                };
                let partial = self.partial_download()?;
                let downloaded = self
                    .download(package, tag, signature, partial.path(), files, on_progress)
                    .await;
                let (package_file, IsSigned(is_signed)) = match downloaded {
                    Err(error) if unusable.is_some() => {
                        return Err(error.context(StoredFileRefused));
                    }
                    downloaded => downloaded?,
                };
                if !is_signed {
                    return Ok(Obtained {
                        package: package_file,
                        temporary: Some(partial),
                    });
                }
                self.keep(package, tag, partial.path(), &package_file.sha256)?
            }
        };
        self.remove_versions(package, |other| other != tag);
        Ok(Obtained::stored(stored))
    }

    /// Downloads `package` from the release `tag` into `directory` and checks it.
    async fn download(
        &self,
        package: &Package,
        tag: &str,
        signature: Signature,
        directory: &Path,
        files: &impl ReleaseFiles,
        on_progress: OnProgress<'_>,
    ) -> Result<(StoredPackage, IsSigned)> {
        let url = package.download_url(tag);
        let paths = Files::in_directory(directory, &url);
        // The SHA-256 first, so that a release without one isn't downloaded for nothing.
        let signed = self.download_signed_sha256(&url, &paths, files).await;
        let (sha256, is_signed) = match signed {
            Ok(sha256) => (sha256, IsSigned(true)),
            Err(error) if signature == Signature::Required => return Err(error),
            Err(error) => {
                let published = fs::read_to_string(&paths.checksum)
                    .ok()
                    .and_then(|checksum| setup::parse_checksum_file(&checksum));
                match published {
                    Some(sha256) => (sha256, IsSigned(false)),
                    None => return Err(error),
                }
            }
        };
        files.download(&url, &paths.package, on_progress).await?;
        let stored = checked_file(paths.package, tag, sha256, &url)?;
        Ok((stored, is_signed))
    }

    async fn download_signed_sha256(
        &self,
        url: &str,
        paths: &Files,
        files: &impl ReleaseFiles,
    ) -> Result<String> {
        let checksum_url = setup::checksum_url(url);
        files
            .download(&checksum_url, &paths.checksum, &|_, _| {})
            .await
            .context("could not download the SHA-256")?;
        files
            .download(
                &setup::signature_url(&checksum_url),
                &paths.signature,
                &|_, _| {},
            )
            .await
            .context("could not download the signature of the SHA-256")?;
        setup::sha256_signed_with(
            &self.signing_key,
            &fs::read_to_string(&paths.checksum)?,
            &fs::read_to_string(&paths.signature)?,
            url,
        )
    }

    /// Moves the checked download in `downloaded`, whose file has the SHA-256 `sha256`, to its
    /// place in the store.
    fn keep(
        &self,
        package: &Package,
        tag: &str,
        downloaded: &Path,
        sha256: &str,
    ) -> Result<StoredPackage> {
        let directory = self.package_directory(package).join(tag);
        let moved = {
            let _tidying = TIDYING.lock();
            fs::create_dir_all(self.package_directory(package))
                .and_then(|()| fs::rename(downloaded, &directory))
        };
        if let Err(error) = moved {
            // Something is there: what another download stored meanwhile, or what was refused
            // and made this download necessary.
            if let Some(stored) = self.verified(package, tag)
                && stored.sha256 == sha256
            {
                return Ok(stored);
            }
            remove_directory(&directory)?;
            fs::rename(downloaded, &directory)
                .with_context(|| format!("can't store {}: {error}", directory.display()))?;
        }
        self.verified(package, tag)
            .with_context(|| format!("{} changed while it was stored", directory.display()))
    }

    /// Removes `package`: every version of it, with all that belongs to it.
    pub fn remove(&self, package: &Package) -> io::Result<()> {
        remove_directory(&self.package_directory(package))?;
        self.remove_empty_directories();
        Ok(())
    }

    fn remove_versions(&self, package: &Package, is_unwanted: impl Fn(&str) -> bool) {
        let directory = self.package_directory(package);
        for tag in self.stored_tags(package) {
            if is_unwanted(&tag)
                && let Err(error) = remove_directory(&directory.join(&tag))
            {
                log::warn!("Can't remove {tag} from {}: {error}", directory.display());
            }
        }
    }

    /// Removes what downloads left behind that never came to their end.
    pub fn remove_abandoned_downloads(&self) {
        let Ok(entries) = fs::read_dir(self.root.join(PARTIAL_DIRECTORY_NAME)) else {
            return;
        };
        for entry in entries.flatten() {
            let is_abandoned =
                entry
                    .metadata()
                    .and_then(|data| data.modified())
                    .is_ok_and(|modified| {
                        modified
                            .elapsed()
                            .is_ok_and(|elapsed| elapsed > ABANDONED_AFTER)
                    });
            if is_abandoned && let Err(error) = remove_directory(&entry.path()) {
                log::warn!("Can't remove {}: {error}", entry.path().display());
            }
        }
        self.remove_empty_directories();
    }

    fn partial_download(&self) -> Result<PartialDownload> {
        let parent = self.root.join(PARTIAL_DIRECTORY_NAME);
        let _tidying = TIDYING.lock();
        let directory = fs::create_dir_all(&parent)
            .and_then(|()| TempDir::new_in(&parent))
            .with_context(|| format!("can't write to {}", parent.display()))?;
        Ok(PartialDownload {
            directory: Some(directory),
            store: self.clone(),
        })
    }

    /// Removes the directories of the store that hold nothing any more, itself last.
    fn remove_empty_directories(&self) {
        let _tidying = TIDYING.lock();
        // Each fails while something is in it, which is as it should be.
        for component in Component::ALL {
            let _ = fs::remove_dir(self.component_directory(component));
        }
        let _ = fs::remove_dir(self.root.join(PARTIAL_DIRECTORY_NAME));
        let _ = fs::remove_dir(&self.root);
    }
}

/// The directory of a download, which goes with this, also when the download is cancelled.
#[derive(Debug)]
struct PartialDownload {
    /// There until this is dropped.
    directory: Option<TempDir>,
    store: Store,
}

impl PartialDownload {
    fn path(&self) -> &Path {
        self.directory.as_ref().map_or(Path::new(""), TempDir::path)
    }
}

impl Drop for PartialDownload {
    fn drop(&mut self) {
        drop(self.directory.take());
        self.store.remove_empty_directories();
    }
}

/// Whether `tag` is `v` and a version, of characters that mean nothing in a path.
fn is_version_tag(tag: &str) -> bool {
    tag.strip_prefix('v').is_some_and(|version| {
        version.starts_with(|c: char| c.is_ascii_digit())
            && version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    })
}

/// Whether a download came with a valid signature.
struct IsSigned(bool);

/// The files a release publishes for a package, in a directory of this computer.
struct Files {
    package: PathBuf,
    checksum: PathBuf,
    signature: PathBuf,
}

impl Files {
    fn in_directory(directory: &Path, url: &str) -> Self {
        let path_of = |url: &str| directory.join(url.rsplit('/').next().unwrap_or(url));
        let checksum_url = setup::checksum_url(url);
        Self {
            package: path_of(url),
            checksum: path_of(&checksum_url),
            signature: path_of(&setup::signature_url(&checksum_url)),
        }
    }
}

/// The file at `path`, once it has the SHA-256 `sha256`.
fn checked_file(path: PathBuf, tag: &str, sha256: String, url: &str) -> Result<StoredPackage> {
    setup::verify_sha256(&path, &sha256, url)?;
    Ok(StoredPackage {
        tag: tag.to_owned(),
        size: fs::metadata(&path)?.len(),
        path,
        sha256,
    })
}

/// Removes `directory` with what is in it. One that isn't there is fine.
fn remove_directory(directory: &Path) -> io::Result<()> {
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
