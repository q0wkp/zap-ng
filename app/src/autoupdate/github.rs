// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: added versioned release file names, release-page lookup for package-manager updates and this fork's release source, and dropped Windows code; renamed the Warp and Zap names to ZapNG.

// ZapNG(Channel::Oss)autoupdate 走 GitHub Releases API,而非 ZapNG 官方
// channel_versions / GCS。本模块只负责"取最新 release 元数据" + "按文件名挑资产";
// 实际的下载落盘 + 打开目录由 mac.rs / linux.rs 完成。

use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context as _, Result};
use lazy_static::lazy_static;
use serde::Deserialize;

const REPO_OWNER: &str = "q0wkp";
const REPO_NAME: &str = "zap-ng";

// GitHub 强制要求 User-Agent;同时显式声明 API 版本避免未来 default 漂移。
pub(super) const USER_AGENT: &str = "ZapNG-Autoupdate";
const ACCEPT: &str = "application/vnd.github+json";
const API_VERSION: &str = "2022-11-28";

pub(super) const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Deserialize)]
pub struct GithubRelease {
    pub tag_name: String,
    pub html_url: String,
    pub assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GithubAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
    /// GitHub Releases API(2024.12+)在 asset 元数据里返回的资产摘要,
    /// 形如 `"sha256:<hex>"`。老 release 没有这个字段时为 None。
    #[serde(default)]
    pub digest: Option<String>,
}

impl GithubAsset {
    /// 解析 `digest` 字段,返回小写的十六进制 SHA-256(64 字符)或 None。
    /// 当前 GitHub 返回的算法只有 sha256;其他算法直接当作 None 让上层跳过校验,
    /// 不去做基于未知算法的"绿色通行证"。
    pub fn sha256_hex(&self) -> Option<String> {
        let raw = self.digest.as_ref()?;
        let hex = raw.strip_prefix("sha256:")?;
        if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            Some(hex.to_ascii_lowercase())
        } else {
            None
        }
    }
}

impl GithubRelease {
    pub fn version(&self) -> &str {
        self.tag_name.trim_start_matches('v')
    }

    pub fn find_asset(&self, expected_name: &str) -> Option<&GithubAsset> {
        self.assets.iter().find(|a| a.name == expected_name)
    }
}

lazy_static! {
    /// 最近一次 fetch 到的 release。fetch_version 写入,download_update 读取。
    /// 这样 download 阶段不必再次请求 GitHub API,也避免 race(两次请求间 release 翻新)。
    static ref LATEST_RELEASE: Mutex<Option<GithubRelease>> = Mutex::new(None);
}

pub fn cached_release() -> Option<GithubRelease> {
    LATEST_RELEASE.lock().ok().and_then(|g| g.clone())
}

/// The page of the latest release, which lists its packages.
#[cfg(target_os = "linux")]
pub(crate) fn release_page_url() -> String {
    cached_release()
        .map(|release| release.html_url)
        .unwrap_or_else(|| format!("https://github.com/{REPO_OWNER}/{REPO_NAME}/releases/latest"))
}

/// The tag of the release `version` (a version without its `v`), as it was published.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn release_tag(version: &str) -> String {
    cached_release()
        .filter(|release| release.version() == version)
        .map(|release| release.tag_name)
        .unwrap_or_else(|| format!("v{version}"))
}

/// The name of the file the release of `version` (a version without its `v`) has for `system`:
/// `zap-ng-<version>-<system>.<extension>`, as .github/workflows/release.yml names it.
fn release_file_name(version: &str, system: &str, extension: &str) -> String {
    format!("zap-ng-{version}-{system}.{extension}")
}

/// The DMG of the release of `version`, for Apple silicon (`arm64`) or for Intel.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn dmg_name(version: &str, arm64: bool) -> String {
    let system = if arm64 {
        "macos-aarch64"
    } else {
        "macos-x86_64"
    };
    release_file_name(version, system, "dmg")
}

/// The AppImage of the release of `version`, which is built for x86_64 only.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn appimage_name(version: &str) -> String {
    release_file_name(version, "linux-x86_64", "AppImage")
}

fn store_cached(release: GithubRelease) {
    if let Ok(mut guard) = LATEST_RELEASE.lock() {
        *guard = Some(release);
    }
}

pub async fn fetch_latest_release(client: &http_client::Client) -> Result<GithubRelease> {
    let url = format!("https://api.github.com/repos/{REPO_OWNER}/{REPO_NAME}/releases/latest");
    log::info!("Fetching latest release from {url}");
    let release: GithubRelease = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", ACCEPT)
        .header("X-GitHub-Api-Version", API_VERSION)
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .context("Failed to call the GitHub Releases API")?
        .error_for_status()
        .context("The GitHub Releases API returned a non-2xx status code")?
        .json()
        .await
        .context("Failed to parse the GitHub Releases JSON")?;
    log::info!(
        "GitHub latest release: tag={} assets={}",
        release.tag_name,
        release.assets.len()
    );
    store_cached(release.clone());
    Ok(release)
}

/// Fetches a release from its `url` in the GitHub Releases API,
/// `https://api.github.com/repos/<owner>/<name>/releases/tags/<tag>`.
#[cfg(target_os = "linux")]
pub(crate) async fn fetch_release(
    client: &http_client::Client,
    url: &str,
) -> Result<GithubRelease> {
    log::info!("Fetching release from {url}");
    client
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", ACCEPT)
        .header("X-GitHub-Api-Version", API_VERSION)
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .context("Failed to call the GitHub Releases API")?
        .error_for_status()
        .context("The GitHub Releases API returned a non-2xx status code")?
        .json()
        .await
        .context("Failed to parse the GitHub Releases JSON")
}

#[cfg(test)]
#[path = "github_tests.rs"]
mod tests;
