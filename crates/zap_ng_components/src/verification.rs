// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Whether a stored file is what its release publishes.
//!
//! The SHA-256 of the file as it is on disk now is compared with the one the release publishes
//! now, whose signature is checked. Without an answer from the release the signed SHA-256 that
//! was stored with the file still has to match. A file that is not the release's is refused
//! from then on, also without the network, until the release vouches for it again or another
//! is downloaded in its place.

use std::io;

use remote_server::transport::ReleaseDownloadError;

/// Why a stored file is not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It does not match the signed SHA-256 stored with it, or that is gone or altered.
    Damaged,
    /// The release publishes another SHA-256.
    NotAsPublished,
    /// What the release publishes as its SHA-256 has no valid signature.
    PublishedUnsigned,
}

impl Refusal {
    /// How the store keeps a refusal that the file and its stored SHA-256 alone don't show.
    pub(crate) fn as_word(self) -> &'static str {
        match self {
            Self::Damaged => "damaged",
            Self::NotAsPublished => "not-as-published",
            Self::PublishedUnsigned => "published-unsigned",
        }
    }

    pub(crate) fn from_word(word: &str) -> Self {
        [Self::Damaged, Self::PublishedUnsigned]
            .into_iter()
            .find(|refusal| refusal.as_word() == word.trim())
            .unwrap_or(Self::NotAsPublished)
    }
}

/// Why it is not known whether a stored file is what the release publishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unknown {
    /// The release could not be asked, most often for want of a network.
    NoAnswer,
    /// The release no longer has the file.
    NoLongerPublished,
}

/// What is known of a stored file. An unknown one matches the signed SHA-256 stored with it and
/// is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verification {
    Verified,
    Unknown(Unknown),
    Refused(Refusal),
}

/// What a release says the SHA-256 of a file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Published {
    Sha256(String),
    /// It publishes one without a valid signature.
    Unsigned,
    Unknown(Unknown),
}

impl Published {
    /// The outcome of downloading a SHA-256 and its signature and checking them.
    pub(crate) fn of(downloaded: anyhow::Result<String>) -> Self {
        let error = match downloaded {
            Ok(sha256) => return Self::Sha256(sha256),
            Err(error) => error,
        };
        log::info!("A stored component can't be compared with its release: {error:#}");
        for cause in error.chain() {
            match cause.downcast_ref::<ReleaseDownloadError>() {
                // The SHA-256 came, and its signature is not there.
                Some(ReleaseDownloadError::NotPublished { url, .. }) if url.ends_with(".asc") => {
                    return Self::Unsigned;
                }
                Some(ReleaseDownloadError::NotPublished { .. }) => {
                    return Self::Unknown(Unknown::NoLongerPublished);
                }
                Some(_) => return Self::Unknown(Unknown::NoAnswer),
                None => {}
            }
            // This computer's files, unless what came is no text.
            if let Some(error) = cause.downcast_ref::<io::Error>()
                && error.kind() != io::ErrorKind::InvalidData
            {
                return Self::Unknown(Unknown::NoAnswer);
            }
        }
        Self::Unsigned
    }
}
