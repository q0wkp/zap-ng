// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Releases made up for the tests, signed with a key of their own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Result, anyhow, bail};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use remote_server::setup;
use remote_server::transport::ReleaseDownloadError;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;

use crate::{OnProgress, Package, ReleaseFiles, Store};

const KEY: [u8; 32] = [7; 32];
const ANOTHER_KEY: [u8; 32] = [8; 32];

/// The files of releases, by URL. `None` as a network is one that is not there.
#[derive(Default)]
pub(crate) struct FakeReleases {
    files: HashMap<String, Vec<u8>>,
    newest: Option<String>,
    is_offline: bool,
    pub(crate) downloaded: Mutex<Vec<String>>,
}

impl FakeReleases {
    pub(crate) fn offline() -> Self {
        Self {
            is_offline: true,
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
        let url = package.download_url(tag);
        let contents = contents_of(package, tag);
        let name = url.rsplit('/').next().unwrap();
        let checksum = format!("{}  {name}\n", hex::encode(Sha256::digest(&contents)));
        let checksum_url = setup::checksum_url(&url);
        self.files.insert(
            setup::signature_url(&checksum_url),
            sign(checksum.as_bytes(), key).into_bytes(),
        );
        self.files.insert(checksum_url, checksum.into_bytes());
        self.files.insert(url, contents);
        self.newest = Some(tag.to_owned());
        self
    }

    /// Serves something else than what the release `tag` signed for `package`.
    pub(crate) fn replacing(mut self, package: &Package, tag: &str) -> Self {
        self.files
            .insert(package.download_url(tag), b"something else".to_vec());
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
    let key = Ed25519KeyPair::from_seed_unchecked(&KEY).unwrap();
    let store = Store::with_signing_key(
        directory.path().join("components"),
        BASE64_STANDARD.encode(key.public_key()),
    );
    (directory, store)
}

/// What `gpg --armor --detach-sign` writes for `document` with an Ed25519 key: a version 4
/// signature packet, here without subpackets.
fn sign(document: &[u8], key: &[u8; 32]) -> String {
    const HASHED: [u8; 6] = [4, 0, 22, 8, 0, 0];
    let mut hasher = Sha256::new();
    hasher.update(document);
    hasher.update(HASHED);
    hasher.update([4, 0xff, 0, 0, 0, HASHED.len() as u8]);
    let digest = hasher.finalize();
    let signature = Ed25519KeyPair::from_seed_unchecked(key)
        .unwrap()
        .sign(&digest);

    let mut body = HASHED.to_vec();
    // No unhashed subpackets, then the start of the digest.
    body.extend([0, 0, digest[0], digest[1]]);
    for half in signature.as_ref().chunks(32) {
        // Each half is a number of 256 bits.
        body.extend([1, 0]);
        body.extend(half);
    }
    let mut packet = vec![0xc2, body.len() as u8];
    packet.extend(body);
    format!(
        "-----BEGIN PGP SIGNATURE-----\n\n{}\n-----END PGP SIGNATURE-----\n",
        BASE64_STANDARD.encode(packet)
    )
}
