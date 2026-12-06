// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Installing an update the user picks: a DMG or an AppImage in a file on this machine, or at an
//! address. It is checked against the release's signed SHA-256 when one lies next to it
//! (`<package>.sha256` and `<package>.sha256.asc`), as a downloaded update is; one that cannot be
//! checked is installed only after the user has been warned. It then takes the running app's
//! place through the same steps as a downloaded update, and ZapNG restarts into it.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context as _, Result};
use channel_versions::VersionInfo;

/// Where the update comes from, as the user gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    Url(String),
}

impl Source {
    /// What the user typed: an `http://` or `https://` address, a `file://` address, or a path
    /// (`~` for the home directory). `None` when it is empty.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if text.starts_with("http://") || text.starts_with("https://") {
            return Some(Self::Url(text.to_owned()));
        }
        if let Some(path) = text.strip_prefix("file://") {
            return Some(Self::File(PathBuf::from(path)));
        }
        if let Some(rest) = text.strip_prefix("~/") {
            if let Some(home) = dirs::home_dir() {
                return Some(Self::File(home.join(rest)));
            }
        }
        Some(Self::File(PathBuf::from(text)))
    }

    /// The package's file name: the last part of the path or address.
    pub fn file_name(&self) -> String {
        match self {
            Self::File(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Self::Url(url) => url
                .split(['?', '#'])
                .next()
                .unwrap_or(url)
                .rsplit('/')
                .next()
                .unwrap_or(url)
                .to_owned(),
        }
    }
}

/// The kind of package this system installs, by its file name's extension.
pub fn package_extension() -> &'static str {
    if cfg!(target_os = "macos") {
        ".dmg"
    } else {
        ".AppImage"
    }
}

/// The version a package's file name gives, `zap-ng-<version>-<system>.<extension>` as releases
/// name them; for another name, the name without its extension.
pub fn version_in_name(name: &str) -> String {
    let stem = name.strip_suffix(package_extension()).unwrap_or(name);
    let Some(rest) = stem.strip_prefix("zap-ng-") else {
        return stem.to_owned();
    };
    for system in ["-macos-", "-linux-"] {
        if let Some((version, _)) = rest.rsplit_once(system) {
            if !version.is_empty() {
                return version.to_owned();
            }
        }
    }
    rest.to_owned()
}

/// A package ready to install, and what its check found.
#[derive(Clone, Debug)]
pub struct Prepared {
    /// The package on this machine: the user's file, or the download of the address.
    pub package: PathBuf,
    /// Its file name, which the warning and the progress show.
    pub name: String,
    pub version: VersionInfo,
    /// Why it could not be checked against the release's signature, when it could not.
    pub unverified: Option<String>,
    pub update_id: String,
}

/// Gets the package to this machine and checks it. Fails when there is nothing to install (no
/// such file, the address does not answer, a package of the wrong kind); a package that only
/// fails the check is returned with the reason, for the user to decide.
pub async fn prepare(source: Source, client: &http_client::Client) -> Result<Prepared> {
    let name = source.file_name();
    let extension = package_extension();
    if !name.ends_with(extension) {
        bail!(
            "{name} is not a{} {extension} file",
            if extension == ".AppImage" { "n" } else { "" }
        );
    }
    let update_id = format!("local-{}", uuid::Uuid::new_v4());

    let (package, checksum, signature) = match &source {
        Source::File(path) => {
            if !path.is_file() {
                bail!("there is no file at {}", path.display());
            }
            let beside = |suffix: &str| {
                let mut file = path.clone().into_os_string();
                file.push(suffix);
                std::fs::read_to_string(PathBuf::from(file)).ok()
            };
            (path.clone(), beside(".sha256"), beside(".sha256.asc"))
        }
        Source::Url(url) => {
            let dir = warp_core::paths::cache_dir()
                .join("autoupdate")
                .join(&update_id);
            async_fs::create_dir_all(&dir).await?;
            let package = dir.join(&name);
            download(client, url, &package).await?;
            let checksum_url = remote_server::setup::checksum_url(url);
            let checksum = super::fetch_release_text(client, &checksum_url).await.ok();
            let signature = super::fetch_release_text(
                client,
                &remote_server::setup::signature_url(&checksum_url),
            )
            .await
            .ok();
            (package, checksum, signature)
        }
    };

    let unverified = check(&package, &name, checksum.as_deref(), signature.as_deref()).err();
    let version = VersionInfo::new(version_in_name(&name));
    Ok(Prepared {
        package,
        name,
        version,
        unverified,
        update_id,
    })
}

/// Checks the package against its SHA-256 and the release's signature of it, and says why it
/// does not pass.
pub fn check(
    package: &Path,
    name: &str,
    checksum: Option<&str>,
    signature: Option<&str>,
) -> std::result::Result<(), String> {
    let Some(checksum) = checksum else {
        return Err(format!("no {name}.sha256 lies next to it"));
    };
    let Some(signature) = signature else {
        return Err(format!("no {name}.sha256.asc lies next to it"));
    };
    remote_server::setup::signed_sha256(checksum, signature, name)
        .map_err(|error| error.to_string())?;
    remote_server::setup::verify_sha256(package, checksum, name).map_err(|error| error.to_string())
}

async fn download(client: &http_client::Client, url: &str, path: &Path) -> Result<()> {
    use futures::StreamExt as _;
    use futures_lite::io::AsyncWriteExt as _;

    let response = client
        .get(url)
        .header("User-Agent", super::github::USER_AGENT)
        .timeout(std::time::Duration::from_secs(600))
        .send()
        .await
        .with_context(|| format!("could not download {url}"))?
        .error_for_status()
        .with_context(|| format!("could not download {url}"))?;
    let mut file = async_fs::File::create(path).await?;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        file.write_all(&chunk.with_context(|| format!("could not download {url}"))?)
            .await?;
    }
    file.sync_data().await?;
    Ok(())
}

/// Puts the package where the update steps expect a downloaded one, ready for
/// `WorkspaceAction::ApplyUpdate`: on macOS the app copied out of the DMG next to the running
/// one, on Linux the AppImage over the running one.
pub async fn stage(prepared: &Prepared) -> Result<()> {
    cfg_if::cfg_if! {
        if #[cfg(target_os = "macos")] {
            super::mac::stage_local_dmg(&prepared.package, &prepared.update_id, &prepared.version)
                .await
        } else if #[cfg(target_os = "linux")] {
            super::linux::install_local_appimage(&prepared.package).await
        } else {
            let _ = prepared;
            bail!("ZapNG cannot install updates on this system")
        }
    }
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
