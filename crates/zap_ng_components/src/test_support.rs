// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Releases made up for the tests, signed with a key of their own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Result, anyhow, bail};
use remote_server::setup;
use remote_server::transport::ReleaseDownloadError;
use tempfile::TempDir;

use crate::test_releases::{self, KEY};
use crate::{OnProgress, Package, ReleaseFiles, Store};

const ANOTHER_KEY: [u8; 32] = [8; 32];

/// The files of releases, by URL. `None` as a network is one that is not there.
#[derive(Default)]
pub(crate) struct FakeReleases {
    files: HashMap<String, Vec<u8>>,
    newest: Option<String>,
    is_offline: bool,
    /// Takes every request and never answers.
    is_silent: bool,
    pub(crate) downloaded: Mutex<Vec<String>>,
}

impl FakeReleases {
    pub(crate) fn offline() -> Self {
        Self {
            is_offline: true,
            ..Self::default()
        }
    }

    pub(crate) fn silent() -> Self {
        Self {
            is_silent: true,
            ..Self::default()
        }
    }

    /// Adds `package` to the release `tag`, which becomes the newest, signed as releases are.
    pub(crate) fn publishing(self, package: &Package, tag: &str) -> Self {
        self.publishing_signed_with(package, tag, &KEY)
    }

    pub(crate) fn publishing_signed_with_another_key(self, package: &Package, tag: &str) -> Self {
        self.publishing_signed_with(package, tag, &ANOTHER_KEY)
    }

    fn publishing_signed_with(mut self, package: &Package, tag: &str, key: &[u8; 32]) -> Self {
        let files = test_releases::published(package, tag, contents_of(package, tag), key);
        self.files.extend(files);
        self.newest = Some(tag.to_owned());
        self
    }

    /// Serves something else than what the release `tag` signed for `package`.
    pub(crate) fn replacing(mut self, package: &Package, tag: &str) -> Self {
        self.files
            .insert(package.download_url(tag), b"something else".to_vec());
        self
    }

    /// Publishes another file for `package` in the release `tag`, signed as releases are.
    pub(crate) fn publishing_another(mut self, package: &Package, tag: &str) -> Self {
        let files = test_releases::published(package, tag, b"another".to_vec(), &KEY);
        self.files.extend(files);
        self
    }

    /// Takes away the files of `package` in the release `tag` whose names end with `suffix`.
    pub(crate) fn without(mut self, package: &Package, tag: &str, suffix: &str) -> Self {
        let url = package.download_url(tag);
        self.files
            .retain(|file, _| !(file.starts_with(&url) && file.ends_with(suffix)));
        self
    }

    pub(crate) fn downloads(&self) -> Vec<String> {
        self.downloaded.lock().unwrap().clone()
    }
}

/// What the release `tag` has for `package`.
pub(crate) fn contents_of(package: &Package, tag: &str) -> Vec<u8> {
    format!("{package:?} of {tag}").into_bytes()
}

impl ReleaseFiles for FakeReleases {
    async fn download(&self, url: &str, path: &Path, on_progress: OnProgress<'_>) -> Result<()> {
        if self.is_silent {
            std::future::pending::<()>().await;
        }
        if self.is_offline {
            bail!(ReleaseDownloadError::Failed {
                url: url.to_owned(),
                reason: "no network".to_owned(),
            });
        }
        let Some(contents) = self.files.get(url) else {
            bail!(ReleaseDownloadError::NotPublished {
                tag: setup::release_tag_in_download_url(url).unwrap().to_owned(),
                url: url.to_owned(),
            });
        };
        std::fs::write(path, contents)?;
        on_progress(contents.len() as u64, Some(contents.len() as u64));
        let name = url.rsplit('/').next().unwrap();
        self.downloaded.lock().unwrap().push(name.to_owned());
        Ok(())
    }

    async fn newest_tag(&self) -> Result<String> {
        self.newest
            .clone()
            .filter(|_| !self.is_offline)
            .ok_or_else(|| anyhow!("no network"))
    }
}

/// An empty store that trusts the releases of [`FakeReleases::publishing`], in a directory
/// that is removed with the first of the two.
pub(crate) fn store() -> (TempDir, Store) {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::with_signing_key(
        directory.path().join("components"),
        test_releases::public_key(),
    );
    (directory, store)
}
