// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The add-on programs that ZapNG downloads to this computer from its releases: which there are
//! ([`Component`]), where they are kept and what is trusted of them ([`Store`]), and how the SSH
//! extension gets from here to a host that cannot download it ([`install::install`]).
//!
//! A new component is a variant of [`Component`]: the store, the downloads, the update after an
//! update of the app and the settings page take the rest from there.

pub mod install;
mod releases;
mod store;
mod verification;

pub use releases::{GitHubReleases, OnProgress, ReleaseFiles, is_not_published};
use remote_server::setup::{self, RemoteArch, RemoteOs, RemotePlatform};
pub use store::{Obtained, Signature, Store, StoredFile, StoredPackage};
pub use verification::{Published, Refusal, Unknown, Verification};

/// An add-on program, published for some platforms by every release of ZapNG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    /// The program ZapNG runs on SSH hosts.
    SshExtension,
}

const SSH_EXTENSION_PLATFORMS: [RemotePlatform; 4] = [
    RemotePlatform {
        os: RemoteOs::Linux,
        arch: RemoteArch::X86_64,
    },
    RemotePlatform {
        os: RemoteOs::Linux,
        arch: RemoteArch::Aarch64,
    },
    RemotePlatform {
        os: RemoteOs::MacOs,
        arch: RemoteArch::Aarch64,
    },
    RemotePlatform {
        os: RemoteOs::MacOs,
        arch: RemoteArch::X86_64,
    },
];

impl Component {
    pub const ALL: [Self; 1] = [Self::SshExtension];

    /// The name of its directory in the store, which stays as it is once released.
    fn directory_name(self) -> &'static str {
        match self {
            Self::SshExtension => "ssh-extension",
        }
    }

    /// The platforms a release has it for, in the order they are listed in.
    fn platforms(self) -> &'static [RemotePlatform] {
        match self {
            Self::SshExtension => &SSH_EXTENSION_PLATFORMS,
        }
    }

    /// The URL of its file in the release `tag`. The release publishes the file's SHA-256 and
    /// the signature of that beside it ([`setup::checksum_url`], [`setup::signature_url`]).
    fn download_url(self, tag: &str, platform: &RemotePlatform) -> String {
        match self {
            Self::SshExtension => setup::download_tarball_url(tag, platform),
        }
    }

    /// The release whose file this build uses: the SSH extension's is the build's own, and there
    /// is none for a build made from no release.
    fn wanted_tag(self) -> Option<&'static str> {
        match self {
            Self::SshExtension => setup::release_tag(),
        }
    }

    pub fn packages(self) -> impl Iterator<Item = Package> {
        self.platforms().iter().map(move |platform| Package {
            component: self,
            platform: platform.clone(),
        })
    }
}

/// A component for one platform: what is downloaded, stored and removed as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub component: Component,
    pub platform: RemotePlatform,
}

impl Package {
    pub fn ssh_extension(platform: RemotePlatform) -> Self {
        Self {
            component: Component::SshExtension,
            platform,
        }
    }

    /// The release whose file this build uses, if it is one in particular.
    pub fn wanted_tag(&self) -> Option<&'static str> {
        self.component.wanted_tag()
    }

    pub fn download_url(&self, tag: &str) -> String {
        self.component.download_url(tag, &self.platform)
    }
}

/// The version a release's tag stands for: the tag without its `v`.
pub fn version_of(tag: &str) -> &str {
    tag.strip_prefix('v').unwrap_or(tag)
}

#[cfg(any(test, feature = "test-util"))]
pub mod test_releases;
#[cfg(test)]
mod test_support;
