// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: tested the signed SHA-256 check and the failed-install detection of the remote-server install, and moved the tests to the new release tags and names; renamed the Warp and Zap names to ZapNG.

#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::process::Stdio;

#[cfg(unix)]
use command::blocking::Command;

use super::*;

#[test]
fn parse_uname_linux_x86_64() {
    let platform = parse_uname_output("Linux x86_64").unwrap();
    assert_eq!(platform.os, RemoteOs::Linux);
    assert_eq!(platform.arch, RemoteArch::X86_64);
}

#[test]
fn parse_uname_linux_aarch64() {
    let platform = parse_uname_output("Linux aarch64").unwrap();
    assert_eq!(platform.os, RemoteOs::Linux);
    assert_eq!(platform.arch, RemoteArch::Aarch64);
}

#[test]
fn parse_uname_darwin_arm64() {
    let platform = parse_uname_output("Darwin arm64").unwrap();
    assert_eq!(platform.os, RemoteOs::MacOs);
    assert_eq!(platform.arch, RemoteArch::Aarch64);
}

#[test]
fn parse_uname_darwin_x86_64() {
    let platform = parse_uname_output("Darwin x86_64").unwrap();
    assert_eq!(platform.os, RemoteOs::MacOs);
    assert_eq!(platform.arch, RemoteArch::X86_64);
}

#[test]
fn parse_uname_unsupported_armv8l() {
    let result = parse_uname_output("Linux armv8l");
    match result {
        Err(crate::transport::Error::UnsupportedArch { arch }) => {
            assert_eq!(arch, "armv8l");
        }
        other => panic!("expected UnsupportedArch, got {other:?}"),
    }
}

#[test]
fn parse_uname_skips_shell_initialization_output() {
    let output = "Last login: Mon Apr  7 10:00:00 2025\nWelcome to Ubuntu\nLinux x86_64";
    let platform = parse_uname_output(output).unwrap();
    assert_eq!(platform.os, RemoteOs::Linux);
    assert_eq!(platform.arch, RemoteArch::X86_64);
}

#[test]
fn parse_uname_trims_whitespace() {
    let platform = parse_uname_output("  Linux x86_64  \n").unwrap();
    assert_eq!(platform.os, RemoteOs::Linux);
    assert_eq!(platform.arch, RemoteArch::X86_64);
}

#[test]
fn parse_uname_unsupported_os() {
    let result = parse_uname_output("Windows x86_64");
    match result {
        Err(crate::transport::Error::UnsupportedOs { os }) => {
            assert_eq!(os, "Windows");
        }
        other => panic!("expected UnsupportedOs, got {other:?}"),
    }
}

#[test]
fn parse_uname_unsupported_arch() {
    let result = parse_uname_output("Linux mips");
    match result {
        Err(crate::transport::Error::UnsupportedArch { arch }) => {
            assert_eq!(arch, "mips");
        }
        other => panic!("expected UnsupportedArch, got {other:?}"),
    }
}

#[test]
fn parse_uname_empty_output() {
    let result = parse_uname_output("");
    assert!(result.is_err());
}

#[test]
fn parse_uname_missing_arch() {
    let result = parse_uname_output("Linux");
    assert!(result.is_err());
}

#[test]
fn identity_dir_name_is_short_hash() {
    let name = remote_server_identity_dir_name("a1b2c3d4-e5f6-7890-abcd-ef1234567890");
    assert_eq!(name.len(), 8, "identity dir should be 8 hex chars: {name}");
    assert!(
        name.chars().all(|c| c.is_ascii_hexdigit()),
        "identity dir should be hex: {name}"
    );
}

#[test]
fn identity_dir_name_is_deterministic() {
    let key = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";
    assert_eq!(
        remote_server_identity_dir_name(key),
        remote_server_identity_dir_name(key)
    );
}

#[test]
fn identity_dir_name_differs_for_different_keys() {
    assert_ne!(
        remote_server_identity_dir_name("key-a"),
        remote_server_identity_dir_name("key-b")
    );
}

#[test]
fn state_is_ready() {
    assert!(RemoteServerSetupState::Ready.is_ready());
    assert!(!RemoteServerSetupState::Checking.is_ready());
    assert!(!RemoteServerSetupState::Initializing.is_ready());
}

#[test]
fn state_is_failed() {
    assert!(
        RemoteServerSetupState::Failed {
            error: "test".into()
        }
        .is_failed()
    );
    assert!(!RemoteServerSetupState::Ready.is_failed());
}

#[test]
fn state_is_terminal() {
    assert!(RemoteServerSetupState::Ready.is_terminal());
    assert!(
        RemoteServerSetupState::Failed {
            error: "test".into()
        }
        .is_terminal()
    );
    assert!(
        RemoteServerSetupState::Unsupported {
            reason: UnsupportedReason::NonGlibc {
                name: "musl".into()
            }
        }
        .is_terminal()
    );
    assert!(!RemoteServerSetupState::Checking.is_terminal());
    assert!(
        !RemoteServerSetupState::Installing {
            progress_percent: None,
        }
        .is_terminal()
    );
    assert!(!RemoteServerSetupState::Updating.is_terminal());
    assert!(!RemoteServerSetupState::Initializing.is_terminal());
}

#[test]
fn parse_preinstall_supported_glibc() {
    let stdout = "required_glibc=2.31\n\
                  libc_family=glibc\n\
                  libc_version=2.35\n\
                  status=supported\n";
    let result = PreinstallCheckResult::parse(stdout);
    assert_eq!(result.status, PreinstallStatus::Supported);
    assert_eq!(result.libc, RemoteLibc::Glibc(GlibcVersion::new(2, 35)));
    assert!(result.is_supported());
}

#[test]
fn parse_preinstall_legacy_glibc_too_old_now_supported() {
    // remote-server 现在是静态 musl 二进制,旧脚本的 `glibc_too_old` 门禁
    // 已失效。即使老 remote 端缓存着旧脚本并报出该理由,客户端也应把它当
    // 作支持处理,而不是回退到 ControlMaster。
    let stdout = "required_glibc=2.17\n\
                  libc_family=glibc\n\
                  libc_version=2.17\n\
                  status=unsupported\n\
                  reason=glibc_too_old\n";
    let result = PreinstallCheckResult::parse(stdout);
    assert_eq!(result.status, PreinstallStatus::Supported);
    assert!(result.is_supported());
}

#[test]
fn parse_preinstall_legacy_non_glibc_now_supported() {
    // 同理:musl/uclibc 宿主在静态二进制下也能运行。旧脚本的 `non_glibc`
    // 不再触发 fall-back。
    let stdout = "required_glibc=2.17\n\
                  libc_family=musl\n\
                  status=unsupported\n\
                  reason=non_glibc\n";
    let result = PreinstallCheckResult::parse(stdout);
    assert_eq!(result.status, PreinstallStatus::Supported);
    assert_eq!(
        result.libc,
        RemoteLibc::NonGlibc {
            name: "musl".to_string()
        }
    );
    assert!(result.is_supported());
}

#[test]
fn parse_preinstall_musl_host_supported() {
    // 新版脚本在 musl 宿主上直接报 `status=supported`。
    let stdout = "required_glibc=2.17\n\
                  libc_family=musl\n\
                  status=supported\n";
    let result = PreinstallCheckResult::parse(stdout);
    assert_eq!(result.status, PreinstallStatus::Supported);
    assert!(result.is_supported());
}

#[test]
fn parse_preinstall_old_glibc_host_supported() {
    // 新版脚本在旧 glibc(< 2.35)宿主上也直接报 `status=supported`。
    let stdout = "required_glibc=2.17\n\
                  libc_family=glibc\n\
                  libc_version=2.17\n\
                  status=supported\n";
    let result = PreinstallCheckResult::parse(stdout);
    assert_eq!(result.status, PreinstallStatus::Supported);
    assert!(result.is_supported());
}

#[test]
fn version_hash_is_deterministic() {
    // version_hash uses the compile-time GIT_RELEASE_TAG which is typically
    // unset in test builds, so it returns None. We test the hashing logic
    // directly instead.
    use std::hash::{Hash, Hasher};

    let version = "v0.2026.05.13.09.15.stable_01";
    let hash = |v: &str| -> String {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        v.hash(&mut hasher);
        format!("{:016x}", hasher.finish())[..8].to_string()
    };

    // Same input produces the same hash.
    assert_eq!(hash(version), hash(version));
    // Different inputs produce different hashes.
    assert_ne!(hash(version), hash("v0.2026.05.14.09.15.stable_01"));
    // Hash is exactly 8 hex chars.
    assert_eq!(hash(version).len(), 8);
    assert!(hash(version).chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn daemon_socket_name_is_short() {
    // Without GIT_RELEASE_TAG (typical in tests), falls back to unversioned.
    let name = daemon_socket_name();
    // In test builds without GIT_RELEASE_TAG, we get "server.sock".
    // In release builds, we get "server-{8hex}.sock" = 24 chars.
    // Either way, the name must be ≤ 24 chars.
    assert!(
        name.len() <= 24,
        "daemon_socket_name is too long ({} chars): {name}",
        name.len()
    );
    assert!(name.starts_with("server"));
    assert!(name.ends_with(".sock"));
}

#[test]
fn daemon_pid_name_is_short() {
    let name = daemon_pid_name();
    assert!(
        name.len() <= 22,
        "daemon_pid_name is too long ({} chars): {name}",
        name.len()
    );
    assert!(name.starts_with("server"));
    assert!(name.ends_with(".pid"));
}

#[test]
fn socket_path_fits_within_sun_path_worst_case() {
    // Worst case: preview channel (longest base dir) + 32-char username
    // (Linux max) + hashed identity (8 chars) + hashed socket (20 chars).
    //
    // Path: /home/{user}/.warp-preview/remote-server/{hash8}/server-{hash8}.sock
    //       6 + 32 + 1 + 29 + 8 + 1 + 20 = 97 bytes → well under 103 (macOS)
    let long_home = "/home/a]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]]";
    let identity_dir = remote_server_identity_dir_name("a1b2c3d4-e5f6-7890-abcd-ef1234567890");
    assert_eq!(identity_dir.len(), 8);

    let hashed_socket = "server-a1b2c3d4.sock";
    let old_socket = "server-v0.2026.05.13.09.15.stable_01.sock";

    // Use .warp-preview (longest channel base dir) for worst case.
    let daemon_dir = format!("{long_home}/.warp-preview/remote-server/{identity_dir}");

    let hashed_path = format!("{daemon_dir}/{hashed_socket}");

    // Must fit within macOS sun_path limit (103 bytes), the stricter of
    // the two platforms.
    assert!(
        hashed_path.len() <= 103,
        "hashed socket path exceeds macOS sun_path limit: {} bytes ({})",
        hashed_path.len(),
        hashed_path,
    );

    // The OLD naming scheme (full version + unhashed identity) should
    // exceed the limit, confirming the regression.
    let old_identity = "a1b2c3d4-e5f6-7890-abcd-ef1234567890"; // 36 chars unhashed
    let old_daemon_dir = format!("{long_home}/.warp-preview/remote-server/{old_identity}");
    let old_full_path = format!("{old_daemon_dir}/{old_socket}");
    assert!(
        old_full_path.len() > 107,
        "old socket path should exceed Linux sun_path limit to confirm the \
         regression: {} bytes ({})",
        old_full_path.len(),
        old_full_path,
    );
}

#[test]
fn parse_uname_linux_amd64() {
    let platform = parse_uname_output("Linux amd64").unwrap();
    assert_eq!(platform.os, RemoteOs::Linux);
    assert_eq!(platform.arch, RemoteArch::X86_64);
}

#[test]
fn parse_uname_unsupported_armv7l() {
    let result = parse_uname_output("Linux armv7l");
    match result {
        Err(crate::transport::Error::UnsupportedArch { arch }) => {
            assert_eq!(arch, "armv7l");
        }
        other => panic!("expected UnsupportedArch, got {other:?}"),
    }
}

#[test]
fn parse_preinstall_missing_status_falls_open() {
    // Garbled / partial script output — missing status field. Confirms
    // the fail-open invariant: anything we can't positively classify as
    // unsupported degrades to Unknown and is treated as supported, so a
    // flaky probe doesn't block the install.
    let stdout = "libc_family=glibc\nlibc_version=2.35\n";
    let result = PreinstallCheckResult::parse(stdout);
    assert_eq!(result.status, PreinstallStatus::Unknown);
    assert!(result.is_supported());
}

#[test]
fn oss_remote_server_dir_uses_zap_ng_namespace() {
    assert_eq!(remote_server_dir(), "~/.zap-ng/remote-server");
}

#[test]
fn oss_binary_name_matches_zap_ng_cli() {
    assert_eq!(binary_name(), "zap-ng");
}

/// A release tag, and the version its files carry.
const RELEASE_TAG: &str = "v2026.07.09.2-mod.1.1";
const RELEASE_VERSION: &str = "2026.07.09.2-mod.1.1";

#[test]
fn release_tarball_url_names_the_file_by_version() {
    let url = release_tarball_url(RELEASE_TAG, "linux", "x86_64");

    assert_eq!(
        url,
        "https://github.com/q0wkp/zap-ng/releases/download/v2026.07.09.2-mod.1.1/zap-ng-ssh-extension-2026.07.09.2-mod.1.1-linux-x86_64.tar.gz"
    );
    assert!(!url.contains("app.warp.dev"));
    assert!(!url.contains("/download/cli"));
}

#[test]
fn download_tarball_url_names_the_platform() {
    let platform = RemotePlatform {
        os: RemoteOs::MacOs,
        arch: RemoteArch::Aarch64,
    };

    assert_eq!(
        download_tarball_url(RELEASE_TAG, &platform),
        release_tarball_url(RELEASE_TAG, "macos", "aarch64")
    );
}

#[test]
fn release_tag_in_download_url_reads_the_tag_of_a_release_file() {
    assert_eq!(
        release_tag_in_download_url(
            "https://github.com/q0wkp/zap-ng/releases/download/v2026.12.04.2-dev.3/\
             zap-ng-ssh-extension-2026.12.04.2-dev.3-linux-x86_64.tar.gz.sha256"
        ),
        Some("v2026.12.04.2-dev.3")
    );
    assert_eq!(
        release_tag_in_download_url("https://github.com/q0wkp/zap-ng/releases/tag/v1"),
        None
    );
}

#[test]
fn release_tag_in_url_reads_the_release_page() {
    assert_eq!(
        release_tag_in_url("https://github.com/q0wkp/zap-ng/releases/tag/v2026.07.09.2-mod.1.1\n"),
        Some(RELEASE_TAG)
    );
    // Where `latest` redirects to in a repository without a release.
    assert_eq!(
        release_tag_in_url("https://github.com/q0wkp/zap-ng/releases"),
        None
    );
    assert_eq!(
        release_tag_in_url("https://github.com/q0wkp/zap-ng/releases/tag/"),
        None
    );
}

#[test]
fn install_script_uses_zap_ng_asset_and_staging_placeholder() {
    let script = install_script_for(
        Some(RELEASE_TAG),
        Some("~/.zap-ng/remote-server/zap-ng-upload.tar.gz"),
        None,
    );

    assert!(
        script.contains("staging_tarball_path=\"~/.zap-ng/remote-server/zap-ng-upload.tar.gz\"")
    );
    assert!(script.contains(&format!("release_tag=\"{RELEASE_TAG}\"")));
    assert!(script.contains(
        "url=\"https://github.com/q0wkp/zap-ng/releases/download/v$release_version/zap-ng-ssh-extension-$release_version-$os_name-$arch_name.tar.gz\""
    ));
    assert!(!script.contains("app.warp.dev"));
    assert!(!script.contains("/download/cli"));
}

/// The program an install script downloads with.
#[derive(Clone, Copy)]
enum Downloader {
    Curl,
    /// On a host without curl.
    Wget,
}

/// What running an install script did.
struct InstallScriptRun {
    exit_code: Option<i32>,
    stderr: String,
    /// The command lines of the downloader's and of shasum's calls, in order.
    calls: Vec<String>,
    /// The home directory the script ran in.
    home: tempfile::TempDir,
}

/// The remote host an install script runs on in [`run_install_script`].
struct RemoteHost<'a> {
    downloader: Downloader,
    /// Where GitHub redirects the newest release's page to.
    latest_location: &'a str,
    /// The files the downloader can fetch, by the last part of their URL, with their contents.
    served: Vec<(String, Vec<u8>)>,
    /// The programs the host doesn't have, besides curl for [`Downloader::Wget`].
    missing: &'a [&'a str],
}

impl<'a> RemoteHost<'a> {
    fn new(downloader: Downloader, latest_location: &'a str) -> Self {
        Self {
            downloader,
            latest_location,
            served: Vec::new(),
            missing: &[],
        }
    }

    fn serving(mut self, name: impl Into<String>, contents: impl Into<Vec<u8>>) -> Self {
        self.served.push((name.into(), contents.into()));
        self
    }
}

/// Runs `script` with `bash`, as the SSH transport does on the remote host, in an empty home
/// directory and with a downloader that records its calls and fetches only what `host` serves:
/// asked for the newest release, it answers as the real one does when GitHub redirects to
/// `host.latest_location` (curl's and GNU Wget's output for q0wkp/zap-ng, seen 2026-11-11); any
/// other download fails.
fn run_install_script(script: &str, host: RemoteHost) -> InstallScriptRun {
    let home = tempfile::tempdir().unwrap();
    // Outside the home directory, whose contents some tests look at.
    let host_dir = tempfile::tempdir().unwrap();
    let calls_file = host_dir.path().join("calls");
    let served_dir = host_dir.path().join("served");
    std::fs::create_dir(&served_dir).unwrap();
    for (name, contents) in &host.served {
        std::fs::write(served_dir.join(name), contents).unwrap();
    }
    let mut missing = host.missing.to_vec();
    let downloader_stub = match host.downloader {
        Downloader::Curl => {
            r#"curl() {
  printf 'curl %s\n' "$*" >> "$CALLS_FILE"
  case "$*" in
    *"$LATEST_RELEASE_URL"*) printf 'HTTP/2 302 \r\nlocation: %s\r\n\r\n' "$LATEST_LOCATION"; return ;;
  esac
  serve "$@" || return 22
}"#
        }
        Downloader::Wget => {
            missing.push("curl");
            r#"wget() {
  printf 'wget %s\n' "$*" >> "$CALLS_FILE"
  case "$*" in
    *"$LATEST_RELEASE_URL"*)
      printf '  HTTP/1.1 302 Found\n  Location: %s\nLocation: %s [following]\n  HTTP/1.1 200 OK\n' \
        "$LATEST_LOCATION" "$LATEST_LOCATION" >&2
      return ;;
  esac
  serve "$@" || return 8
}"#
        }
    };
    // `serve` copies the served file that the URL among its arguments names to the path after
    // -o or -O. shasum, which many Linux hosts lack, is computed with sha256sum.
    let stubs = format!(
        r#"command() {{
  if [ "$1" = -v ]; then
    case " $MISSING_COMMANDS " in *" $2 "*) return 1 ;; esac
  fi
  builtin command "$@"
}}
serve() {{
  local arg url= out= previous=
  for arg in "$@"; do
    case "$previous" in -o|-O) out=$arg ;; esac
    case "$arg" in https://*) url=$arg ;; esac
    previous=$arg
  done
  [ -n "$url" ] && [ -n "$out" ] && [ -f "$SERVED_DIR/${{url##*/}}" ] || return 1
  cp "$SERVED_DIR/${{url##*/}}" "$out"
}}
shasum() {{
  printf 'shasum %s\n' "$*" >> "$CALLS_FILE"
  [ "$*" = "-a 256" ] || return 1
  builtin command sha256sum 2>/dev/null || builtin command shasum -a 256
}}
{downloader_stub}"#
    );

    let output = command::blocking::Command::new("bash")
        .arg("-c")
        .arg(format!("{stubs}\n{script}"))
        .env("HOME", home.path())
        .env("CALLS_FILE", &calls_file)
        .env("SERVED_DIR", &served_dir)
        .env("MISSING_COMMANDS", missing.join(" "))
        .env("LATEST_RELEASE_URL", latest_release_url())
        .env("LATEST_LOCATION", host.latest_location)
        .output()
        .unwrap();

    InstallScriptRun {
        exit_code: output.status.code(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        calls: std::fs::read_to_string(&calls_file)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect(),
        home,
    }
}

/// The URL of the tarball that the release [`RELEASE_TAG`] has for the system the tests run on,
/// which the install script takes for the remote host.
fn release_tarball_url_of_this_system() -> String {
    // The names the script and the release workflow give this system.
    let os = match std::env::consts::OS {
        "macos" => "macos",
        "linux" => "linux",
        other => panic!("the install script doesn't support {other}"),
    };
    let arch = std::env::consts::ARCH;
    let url = release_tarball_url(RELEASE_TAG, os, arch);
    assert!(url.ends_with(&format!(
        "/zap-ng-ssh-extension-{RELEASE_VERSION}-{os}-{arch}.tar.gz"
    )));
    url
}

/// Where GitHub redirects `latest` to while [`RELEASE_TAG`] is the newest release.
const LATEST_LOCATION: &str = "https://github.com/q0wkp/zap-ng/releases/tag/v2026.07.09.2-mod.1.1";

/// The last part of `url`, the name of the file it downloads.
fn file_name_in_url(url: &str) -> &str {
    url.rsplit_once('/').unwrap().1
}

/// The SHA-256 of `contents` in lower-case hex.
fn sha256_hex(contents: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(contents))
}

/// A release's SHA-256 file for the file `name` with `contents`, as `sha256sum` writes it.
fn checksum_file(name: &str, contents: &[u8]) -> String {
    format!("{}  {name}\n", sha256_hex(contents))
}

/// A CLI tarball as the release workflow packs it, with the binary at its top.
fn cli_tarball() -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(binary_name()), "#!/bin/sh\necho zap-ng\n").unwrap();
    std::fs::create_dir(dir.path().join("resources")).unwrap();
    let tarball = dir.path().join("cli.tar.gz");
    let status = command::blocking::Command::new("tar")
        .arg("czf")
        .arg(&tarball)
        .arg("-C")
        .arg(dir.path())
        .arg(binary_name())
        .arg("resources")
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::read(tarball).unwrap()
}

/// Where the install script that ran in `home` installs the binary.
fn installed_binary(home: &std::path::Path) -> std::path::PathBuf {
    std::path::PathBuf::from(remote_server_binary().replacen('~', home.to_str().unwrap(), 1))
}

/// What the install directory in `home` holds besides the installed binary, such as a staging
/// directory left behind.
fn install_dir_leftovers(home: &std::path::Path) -> Vec<String> {
    let install_dir =
        std::path::PathBuf::from(remote_server_dir().replacen('~', home.to_str().unwrap(), 1));
    let binary = installed_binary(home);
    std::fs::read_dir(install_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| *path != binary)
        .filter(|path| {
            path.file_name().and_then(|name| name.to_str()) != Some(BUNDLED_RESOURCES_DIR_NAME)
        })
        .map(|path| path.display().to_string())
        .collect()
}

#[test]
fn install_script_downloads_the_tarball_of_its_release_tag() {
    let script = install_script_for(Some(RELEASE_TAG), None, None);
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);
    // The newest release is another one, which a build with a tag doesn't ask for.
    let host = RemoteHost::new(
        Downloader::Curl,
        "https://github.com/q0wkp/zap-ng/releases/tag/v2026.07.09.2-mod.5",
    )
    .serving(format!("{name}.sha256"), checksum_file(name, b"tarball"));
    let run = run_install_script(&script, host);

    // The SHA-256 first, then the tarball.
    assert_eq!(run.calls.len(), 2, "{:?}", run.calls);
    let checksum_url = checksum_url(&url);
    assert!(
        run.calls[0].split(' ').any(|arg| arg == checksum_url),
        "{:?}",
        run.calls
    );
    assert!(
        run.calls[1].split(' ').any(|arg| arg == url),
        "{:?}",
        run.calls
    );
    // The exit code of the curl that failed to download.
    assert_eq!(run.exit_code, Some(22), "{}", run.stderr);
}

#[test]
fn install_script_without_release_tag_downloads_the_newest_release_with_curl() {
    let script = install_script_for(None, None, None);
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);
    let host = RemoteHost::new(Downloader::Curl, LATEST_LOCATION)
        .serving(format!("{name}.sha256"), checksum_file(name, b"tarball"));
    let run = run_install_script(&script, host);

    assert_eq!(run.calls.len(), 3, "{:?}", run.calls);
    assert!(run.calls[0].starts_with("curl "), "{:?}", run.calls);
    assert!(
        run.calls[0].contains(&latest_release_url()),
        "{:?}",
        run.calls
    );
    assert!(
        run.calls[2].split(' ').any(|arg| arg == url),
        "{:?}",
        run.calls
    );
    assert_eq!(run.exit_code, Some(22), "{}", run.stderr);
}

#[test]
fn install_script_without_release_tag_downloads_the_newest_release_with_wget() {
    let script = install_script_for(None, None, None);
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);
    let host = RemoteHost::new(Downloader::Wget, LATEST_LOCATION)
        .serving(format!("{name}.sha256"), checksum_file(name, b"tarball"));
    let run = run_install_script(&script, host);

    assert_eq!(run.calls.len(), 3, "{:?}", run.calls);
    assert!(run.calls[0].starts_with("wget "), "{:?}", run.calls);
    assert!(
        run.calls[0].contains(&latest_release_url()),
        "{:?}",
        run.calls
    );
    assert!(
        run.calls[2].split(' ').any(|arg| arg == url),
        "{:?}",
        run.calls
    );
    // The exit code of the wget that failed to download.
    assert_eq!(run.exit_code, Some(8), "{}", run.stderr);
}

#[test]
fn every_download_of_the_install_script_gives_up_in_time() {
    let script = install_script_with_network_timeout(None, None, None, Duration::from_secs(7));
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);
    for (downloader, limits) in [
        (
            Downloader::Curl,
            "--connect-timeout 7 --speed-limit 1 --speed-time 7",
        ),
        (Downloader::Wget, "-T 7 -t 1"),
    ] {
        let host = RemoteHost::new(downloader, LATEST_LOCATION)
            .serving(format!("{name}.sha256"), checksum_file(name, b"tarball"));
        let run = run_install_script(&script, host);
        // The newest release, the SHA-256 and the tarball.
        assert_eq!(run.calls.len(), 3, "{:?}", run.calls);
        for call in &run.calls {
            assert!(call.contains(limits), "{call}");
        }
    }
}

#[test]
fn install_script_without_release_tag_fails_when_no_release_is_found() {
    let script = install_script_for(None, None, None);
    // Where `latest` redirects to in a repository without a release.
    let no_release = "https://github.com/q0wkp/zap-ng/releases";

    for downloader in [Downloader::Curl, Downloader::Wget] {
        let run = run_install_script(&script, RemoteHost::new(downloader, no_release));

        // Only the lookup, and no download.
        assert_eq!(run.calls.len(), 1, "{:?}", run.calls);
        // Not 2, after which the client wouldn't try to download and upload the tarball itself.
        assert_eq!(run.exit_code, Some(1), "{}", run.stderr);
        assert!(
            run.stderr.contains("could not find the newest release"),
            "{}",
            run.stderr
        );
    }
}

#[test]
fn install_script_installs_a_tarball_whose_sha256_matches() {
    let script = install_script_for(Some(RELEASE_TAG), None, None);
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);
    let tarball = cli_tarball();

    for downloader in [Downloader::Curl, Downloader::Wget] {
        let host = RemoteHost::new(downloader, LATEST_LOCATION)
            .serving(format!("{name}.sha256"), checksum_file(name, &tarball))
            .serving(name, tarball.clone());
        let run = run_install_script(&script, host);

        assert_eq!(run.exit_code, Some(0), "{}", run.stderr);
        assert!(installed_binary(run.home.path()).is_file());
        assert!(
            install_dir_leftovers(run.home.path()).is_empty(),
            "{:?}",
            install_dir_leftovers(run.home.path())
        );
    }
}

#[test]
fn install_script_verifies_with_shasum_without_sha256sum() {
    let script = install_script_for(Some(RELEASE_TAG), None, None);
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);
    let tarball = cli_tarball();

    // As on macOS, which has shasum only.
    let mut host = RemoteHost::new(Downloader::Curl, LATEST_LOCATION)
        .serving(format!("{name}.sha256"), checksum_file(name, &tarball))
        .serving(name, tarball);
    host.missing = &["sha256sum"];
    let run = run_install_script(&script, host);

    assert_eq!(run.exit_code, Some(0), "{}", run.stderr);
    assert!(
        run.calls.iter().any(|call| call == "shasum -a 256"),
        "{:?}",
        run.calls
    );
    assert!(installed_binary(run.home.path()).is_file());

    // A mismatch is found with shasum as well.
    let mut host = RemoteHost::new(Downloader::Curl, LATEST_LOCATION)
        .serving(
            format!("{name}.sha256"),
            checksum_file(name, b"another tarball"),
        )
        .serving(name, cli_tarball());
    host.missing = &["sha256sum"];
    let run = run_install_script(&script, host);
    assert_eq!(run.exit_code, Some(6), "{}", run.stderr);
}

#[test]
fn install_script_refuses_a_tarball_whose_sha256_differs() {
    let script = install_script_for(Some(RELEASE_TAG), None, None);
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);
    let host = RemoteHost::new(Downloader::Curl, LATEST_LOCATION)
        .serving(
            format!("{name}.sha256"),
            checksum_file(name, b"another tarball"),
        )
        .serving(name, cli_tarball());
    let run = run_install_script(&script, host);

    assert_eq!(run.exit_code, Some(6), "{}", run.stderr);
    assert!(run.stderr.contains("SHA-256 mismatch"), "{}", run.stderr);
    assert!(run.stderr.contains(&url), "{}", run.stderr);
    // Neither installed nor left behind extracted.
    assert!(!installed_binary(run.home.path()).exists());
    assert!(
        install_dir_leftovers(run.home.path()).is_empty(),
        "{:?}",
        install_dir_leftovers(run.home.path())
    );
}

#[test]
fn install_script_refuses_a_release_without_sha256() {
    let script = install_script_for(Some(RELEASE_TAG), None, None);
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);

    for downloader in [Downloader::Curl, Downloader::Wget] {
        // As a release made before checksums were published.
        let host = RemoteHost::new(downloader, LATEST_LOCATION).serving(name, cli_tarball());
        let run = run_install_script(&script, host);

        assert_eq!(run.exit_code, Some(5), "{}", run.stderr);
        assert!(run.stderr.contains(&checksum_url(&url)), "{}", run.stderr);
        // The tarball isn't downloaded.
        assert_eq!(run.calls.len(), 1, "{:?}", run.calls);
        assert!(!installed_binary(run.home.path()).exists());
    }
}

#[test]
fn install_script_refuses_a_sha256_file_without_sha256() {
    let script = install_script_for(Some(RELEASE_TAG), None, None);
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);

    for contents in ["", "Not Found\n", "0123abcd  short\n"] {
        let host = RemoteHost::new(Downloader::Curl, LATEST_LOCATION)
            .serving(format!("{name}.sha256"), contents)
            .serving(name, cli_tarball());
        let run = run_install_script(&script, host);

        assert_eq!(run.exit_code, Some(5), "{contents:?}: {}", run.stderr);
        assert!(run.stderr.contains("holds no SHA-256"), "{}", run.stderr);
        assert!(!installed_binary(run.home.path()).exists());
    }
}

#[test]
fn install_script_without_sha256_program_downloads_nothing() {
    let script = install_script_for(Some(RELEASE_TAG), None, None);
    let mut host = RemoteHost::new(Downloader::Curl, LATEST_LOCATION);
    host.missing = &["sha256sum", "shasum"];
    let run = run_install_script(&script, host);

    // Not 2, so that the client downloads, verifies and uploads the tarball itself.
    assert_eq!(run.exit_code, Some(4), "{}", run.stderr);
    assert!(
        run.stderr.contains("neither sha256sum nor shasum"),
        "{}",
        run.stderr
    );
    assert!(run.calls.is_empty(), "{:?}", run.calls);
}

#[test]
fn install_script_extracts_an_uploaded_tarball_without_sha256_program() {
    // The client verified the tarball it uploaded.
    let fake_home = tempfile::tempdir().unwrap();
    let uploaded = fake_home.path().join(SCP_UPLOAD_TARBALL_NAME);
    std::fs::write(&uploaded, cli_tarball()).unwrap();
    let script = install_script_for(Some(RELEASE_TAG), Some(uploaded.to_str().unwrap()), None);

    let output = command::blocking::Command::new("bash")
        .arg("-c")
        .arg(format!(
            "command() {{ case \"$1 $2\" in '-v sha256sum'|'-v shasum') return 1 ;; esac; builtin command \"$@\"; }}\n{script}"
        ))
        .env("HOME", fake_home.path())
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(installed_binary(fake_home.path()).is_file());
}

#[test]
fn install_script_refuses_an_uploaded_tarball_that_is_not_the_one_sent() {
    let sent = cli_tarball();
    let mut altered = sent.clone();
    *altered.last_mut().unwrap() ^= 1;
    for (arrived, exit_code) in [(&sent, 0), (&altered, 6)] {
        let directory = tempfile::tempdir().unwrap();
        let uploaded = directory.path().join(SCP_UPLOAD_TARBALL_NAME);
        std::fs::write(&uploaded, arrived).unwrap();
        let script = install_script_for(
            Some(RELEASE_TAG),
            Some(uploaded.to_str().unwrap()),
            Some(&sha256_hex(&sent)),
        );
        let run = run_install_script(&script, RemoteHost::new(Downloader::Curl, LATEST_LOCATION));
        assert_eq!(run.exit_code, Some(exit_code), "{}", run.stderr);
        assert_eq!(installed_binary(run.home.path()).is_file(), exit_code == 0);
        assert!(run.calls.iter().all(|call| !call.starts_with("curl")));
        assert_eq!(install_dir_leftovers(run.home.path()), [""; 0]);
    }
}

#[test]
fn checksum_url_appends_sha256_to_the_tarball() {
    let url = release_tarball_url(RELEASE_TAG, "linux", "x86_64");
    assert_eq!(checksum_url(&url), format!("{url}.sha256"));
    assert!(install_script_for(Some(RELEASE_TAG), None, None).contains(
        "checksum_url=\"https://github.com/q0wkp/zap-ng/releases/download/v$release_version/zap-ng-ssh-extension-$release_version-$os_name-$arch_name.tar.gz.sha256\""
    ));
}

#[test]
fn parse_checksum_file_reads_sha256sum_output() {
    let sha256 = sha256_hex(b"tarball");
    assert_eq!(
        parse_checksum_file(&format!("{sha256}  zap-ng.tar.gz\n")),
        Some(sha256.clone())
    );
    // shasum's binary mode marker, and no name or newline at all.
    assert_eq!(
        parse_checksum_file(&format!("{sha256} *zap-ng.tar.gz")),
        Some(sha256.clone())
    );
    assert_eq!(
        parse_checksum_file(&sha256.to_uppercase()),
        Some(sha256.clone())
    );
    assert_eq!(parse_checksum_file(""), None);
    assert_eq!(parse_checksum_file("Not Found"), None);
    assert_eq!(parse_checksum_file(&sha256[1..]), None);
    assert_eq!(parse_checksum_file(&format!("{sha256}0")), None);
}

#[test]
fn verify_sha256_accepts_only_the_published_sha256() {
    let dir = tempfile::tempdir().unwrap();
    let tarball = dir.path().join("zap-ng.tar.gz");
    std::fs::write(&tarball, b"tarball").unwrap();

    verify_sha256(
        &tarball,
        &checksum_file("zap-ng.tar.gz", b"tarball"),
        "zap-ng.tar.gz",
    )
    .unwrap();

    let error = verify_sha256(
        &tarball,
        &checksum_file("zap-ng.tar.gz", b"other"),
        "zap-ng.tar.gz",
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("SHA-256 mismatch for zap-ng.tar.gz"),
        "{error}"
    );
    assert!(error.contains(&sha256_hex(b"tarball")), "{error}");

    let error = verify_sha256(&tarball, "Not Found", "zap-ng.tar.gz")
        .unwrap_err()
        .to_string();
    assert!(error.contains("holds no SHA-256"), "{error}");
}

/// Runs [`previous_install_check_command`] against `fake_home` and returns
/// whether it found a prior install.
fn run_previous_install_check(fake_home: &std::path::Path) -> bool {
    let output = command::blocking::Command::new("bash")
        .arg("-c")
        .arg(previous_install_check_command())
        .env("HOME", fake_home)
        .output()
        .expect("failed to run previous install check");
    match output.status.code() {
        Some(0) => true,
        Some(1) => false,
        code => panic!(
            "previous install check exited with {code:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        ),
    }
}

#[test]
fn previous_install_check_ignores_what_a_failed_install_leaves() {
    let fake_home = tempfile::tempdir().unwrap();
    let resolve_remote_path =
        |path: String| path.replacen('~', fake_home.path().to_str().unwrap(), 1);
    let install_dir = std::path::PathBuf::from(resolve_remote_path(remote_server_dir()));

    assert!(!run_previous_install_check(fake_home.path()));

    // An install whose tarball never arrived fails after creating the
    // install directory.
    let missing_tarball = fake_home.path().join("missing.tar.gz");
    let install_output = command::blocking::Command::new("bash")
        .arg("-c")
        .arg(install_script(
            ChannelState::app_version(),
            Some(missing_tarball.to_str().unwrap()),
            None,
        ))
        .env("HOME", fake_home.path())
        .output()
        .expect("failed to run install script");
    assert!(!install_output.status.success());
    assert!(install_dir.is_dir());
    assert!(!run_previous_install_check(fake_home.path()));

    // Interrupted installs can also leave a staging directory and the
    // uploaded tarball behind.
    std::fs::create_dir(install_dir.join(".install.AbC123")).unwrap();
    std::fs::write(install_dir.join(SCP_UPLOAD_TARBALL_NAME), "").unwrap();
    assert!(!run_previous_install_check(fake_home.path()));

    // The daemon's directories outlast the removal of a stale binary.
    std::fs::create_dir(install_dir.join(remote_server_identity_dir_name("identity"))).unwrap();
    assert!(run_previous_install_check(fake_home.path()));
}

#[test]
fn previous_install_check_finds_an_installed_binary() {
    let fake_home = tempfile::tempdir().unwrap();
    let binary = std::path::PathBuf::from(remote_server_binary().replacen(
        '~',
        fake_home.path().to_str().unwrap(),
        1,
    ));
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    std::fs::write(&binary, "#!/bin/sh\n").unwrap();
    assert!(run_previous_install_check(fake_home.path()));
}

#[test]
fn install_script_takes_the_sha256_from_the_client_without_downloading_it() {
    let url = release_tarball_url_of_this_system();
    let name = file_name_in_url(&url);
    let tarball = cli_tarball();

    // The release's own SHA-256 file is not served: asking for it would fail the install.
    let script = install_script_for(Some(RELEASE_TAG), None, Some(&sha256_hex(&tarball)));
    let host = RemoteHost::new(Downloader::Curl, LATEST_LOCATION).serving(name, tarball.clone());
    let run = run_install_script(&script, host);
    assert_eq!(run.exit_code, Some(0), "{}", run.stderr);
    assert!(installed_binary(run.home.path()).is_file());
    assert!(
        !run.calls.iter().any(|call| call.contains(".sha256")),
        "{:?}",
        run.calls
    );

    // A tarball with another SHA-256 is refused, also when the release's file agrees with it.
    let script = install_script_for(
        Some(RELEASE_TAG),
        None,
        Some(&sha256_hex(b"the signed one")),
    );
    let host = RemoteHost::new(Downloader::Curl, LATEST_LOCATION)
        .serving(format!("{name}.sha256"), checksum_file(name, &tarball))
        .serving(name, tarball);
    let run = run_install_script(&script, host);
    assert_eq!(run.exit_code, Some(6), "{}", run.stderr);
    assert!(!installed_binary(run.home.path()).exists());
}

/// An OpenPGP key made for these tests, and what `gpg --armor --detach-sign`, the release
/// workflow's command, signed [`SIGNED_CHECKSUM_FILE`] with (GnuPG 2.4.4).
const TEST_PUBLIC_KEY: &str = "6+VKv3NMZ7MHp04oI5D579fUS2sds8sBP45DVqRH39U=";
const SIGNED_CHECKSUM_FILE: &str = "db4b4d0d1cb480bf9aeea253771c00febe627f236765fa37d6a5614f079a3aa0  zap-ng-ssh-extension-2026.07.09.2-mod.1.1-linux-x86_64.tar.gz\n";
const TEST_SIGNATURE: &str = "-----BEGIN PGP SIGNATURE-----

iHUEABYKAB0WIQS8DZ3z4H/PNtcWzB2/Uth/zWn/1AUCayClOgAKCRC/Uth/zWn/
1CxZAP4jvVGx8GvLlyvQ6eVknKgFHfWz+P7hEKFvOz66MrWv1gD9FGshdwtfISEJ
RAQ1v+CJAUuFNI4WXW6+RRt2dh6/fgI=
=UM0g
-----END PGP SIGNATURE-----
";

#[test]
fn signed_sha256_file_gives_its_sha256() {
    let url = release_tarball_url(RELEASE_TAG, "linux", "x86_64");
    assert_eq!(
        sha256_signed_with(TEST_PUBLIC_KEY, SIGNED_CHECKSUM_FILE, TEST_SIGNATURE, &url).unwrap(),
        "db4b4d0d1cb480bf9aeea253771c00febe627f236765fa37d6a5614f079a3aa0"
    );
}

#[test]
fn sha256_file_changed_after_signing_is_refused() {
    let url = release_tarball_url(RELEASE_TAG, "linux", "x86_64");
    let changed = SIGNED_CHECKSUM_FILE.replacen("db4b", "0000", 1);
    let error = sha256_signed_with(TEST_PUBLIC_KEY, &changed, TEST_SIGNATURE, &url).unwrap_err();
    assert!(error.to_string().contains("signature"), "{error}");

    // Signed with another key than the client's.
    let error = sha256_signed_with(
        RELEASE_SIGNING_PUBLIC_KEY,
        SIGNED_CHECKSUM_FILE,
        TEST_SIGNATURE,
        &url,
    )
    .unwrap_err();
    assert!(error.to_string().contains("signature"), "{error}");

    // Not a signature at all, one cut short, and one with a byte of its hashed fields changed.
    let truncated = TEST_SIGNATURE.replacen("RAQ1v+CJAUuFNI4WXW6+RRt2dh6/fgI=\n", "", 1);
    let altered = TEST_SIGNATURE.replacen("iHUEABYKAB0W", "iHUEABYKAB0X", 1);
    for (signature, expected) in [
        ("not a signature", "can't be read"),
        (truncated.as_str(), "can't be read"),
        (altered.as_str(), "does not carry"),
    ] {
        let error =
            sha256_signed_with(TEST_PUBLIC_KEY, SIGNED_CHECKSUM_FILE, signature, &url).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn signed_sha256_file_of_another_tarball_is_refused() {
    // The same release's file for another system, and another release's for this one.
    for url in [
        release_tarball_url(RELEASE_TAG, "macos", "aarch64"),
        release_tarball_url("v2026.01.01.1", "linux", "x86_64"),
    ] {
        let error = sha256_signed_with(TEST_PUBLIC_KEY, SIGNED_CHECKSUM_FILE, TEST_SIGNATURE, &url)
            .unwrap_err();
        assert!(error.to_string().contains("signed, but for"), "{error}");
    }
}

#[test]
fn release_signing_key_is_an_ed25519_public_key() {
    use base64::prelude::{BASE64_STANDARD, Engine as _};
    let key = BASE64_STANDARD
        .decode(RELEASE_SIGNING_PUBLIC_KEY.trim())
        .unwrap();
    assert_eq!(key.len(), 32);
}

#[test]
fn bundled_resources_dir_is_global_and_version_independent() {
    let dir = remote_server_bundled_resources_dir();
    assert_eq!(
        dir,
        format!("{}/{}", remote_server_dir(), BUNDLED_RESOURCES_DIR_NAME)
    );
    // The whole point of the global location: no version in the path.
    assert!(!dir.contains(remote_server_artifact_version()));
}

#[test]
fn binary_check_runs_version() {
    assert_eq!(
        binary_check_command(),
        format!("{} --version", remote_server_binary())
    );
}

#[test]
fn removal_command_removes_binary_but_leaves_global_resources() {
    let command = remote_server_removal_command();
    assert_eq!(command, format!("rm -f {}", remote_server_binary()));
    assert!(!command.contains(BUNDLED_RESOURCES_DIR_NAME));
}

#[test]
fn install_script_substitutes_bundled_resources_dir_name() {
    let script = install_script(ChannelState::app_version(), None, None);
    assert!(!script.contains("{bundled_resources_dir_name}"));
    assert!(script.contains(&format!("$install_dir/{BUNDLED_RESOURCES_DIR_NAME}")));
}

#[cfg(unix)]
fn make_test_tarball(
    test_root: &std::path::Path,
    tarball_name: &str,
    skill_content: &str,
    include_decoy: bool,
) -> std::path::PathBuf {
    let tar_source = test_root.join(format!("tar-source-{tarball_name}"));
    let resources = tar_source.join("resources/bundled/skills/test-skill");
    let tarball = test_root.join(format!("{tarball_name}.tar.gz"));
    fs::create_dir_all(&resources).unwrap();
    fs::write(
        tar_source.join("oz-test"),
        "#!/usr/bin/env bash\n[ \"$1\" = \"--version\" ]\n",
    )
    .unwrap();
    fs::write(resources.join("SKILL.md"), skill_content).unwrap();
    if include_decoy {
        // Decoy: skills may ship companion files whose names also start
        // with `oz`. The installer must not mistake them for the executable.
        fs::write(
            resources.join("oz-decoy.sh"),
            "#!/usr/bin/env bash\nexit 1\n",
        )
        .unwrap();
    }

    let tar_output = Command::new("tar")
        .arg("-czf")
        .arg(&tarball)
        .arg("-C")
        .arg(&tar_source)
        .arg("oz-test")
        .arg("resources")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("failed to create test tarball");
    assert!(
        tar_output.status.success(),
        "tar failed: {}",
        String::from_utf8_lossy(&tar_output.stderr)
    );
    tarball
}

#[cfg(unix)]
fn run_install_script_with_tarball(tarball: &std::path::Path, fake_home: &std::path::Path) {
    let script = install_script(
        ChannelState::app_version(),
        Some(tarball.to_str().unwrap()),
        None,
    );
    let install_output = Command::new("bash")
        .arg("-c")
        .arg(&script)
        .env("HOME", fake_home)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("failed to run install script");
    assert!(
        install_output.status.success(),
        "install failed: {}",
        String::from_utf8_lossy(&install_output.stderr)
    );
}

#[cfg(unix)]
#[test]
fn install_script_installs_binary_and_global_resources() {
    let test_root = std::env::temp_dir().join(format!(
        "remote-server-global-install-{}",
        uuid::Uuid::new_v4()
    ));
    let fake_home = test_root.join("home");
    fs::create_dir_all(&fake_home).unwrap();

    let tarball = make_test_tarball(&test_root, "first", "test skill", true);
    run_install_script_with_tarball(&tarball, &fake_home);

    let resolve_remote_path = |path: String| path.replacen('~', fake_home.to_str().unwrap(), 1);
    let binary = resolve_remote_path(remote_server_binary());
    let resources = resolve_remote_path(remote_server_bundled_resources_dir());
    let skill_md = std::path::Path::new(&resources).join("bundled/skills/test-skill/SKILL.md");

    assert!(fs::metadata(&binary).unwrap().is_file());
    assert!(fs::metadata(&resources).unwrap().is_dir());
    assert_eq!(fs::read_to_string(&skill_md).unwrap(), "test skill");
    assert!(
        std::path::Path::new(&resources)
            .join("bundled/skills/test-skill/oz-decoy.sh")
            .is_file()
    );

    let check_output = Command::new("bash")
        .arg("-c")
        .arg(binary_check_command())
        .env("HOME", &fake_home)
        .output()
        .expect("failed to run binary check command");
    assert!(check_output.status.success());

    // A later install fully replaces the global resources (last install
    // wins): updated content lands and files absent from the new artifact
    // disappear, proving a swap rather than a merge.
    let second_tarball = make_test_tarball(&test_root, "second", "updated skill", false);
    run_install_script_with_tarball(&second_tarball, &fake_home);
    assert_eq!(fs::read_to_string(&skill_md).unwrap(), "updated skill");
    assert!(
        !std::path::Path::new(&resources)
            .join("bundled/skills/test-skill/oz-decoy.sh")
            .exists()
    );

    // Removal deletes the binary but leaves the global resources for the
    // next install to overwrite.
    let removal_output = Command::new("bash")
        .arg("-c")
        .arg(remote_server_removal_command())
        .env("HOME", &fake_home)
        .output()
        .expect("failed to run removal command");
    assert!(removal_output.status.success());
    assert!(!std::path::Path::new(&binary).exists());
    assert!(fs::metadata(&resources).unwrap().is_dir());

    fs::remove_dir_all(test_root).unwrap();
}

#[test]
fn is_versioned_binary_name_takes_only_versioned_binaries() {
    let name = binary_name();
    for versioned in [
        format!("{name}-v0.2026.12.10.08.08.stable_01"),
        format!("{name}-v1"),
        format!("{name}-0.1.0"),
    ] {
        assert!(is_versioned_binary_name(&versioned), "{versioned}");
    }
    for other in [
        name.to_owned(),
        format!("{name}-"),
        format!("{name}-v"),
        format!("{name}-upload-1234.tar.gz"),
        format!("{name}-v0.3.0.tar.gz"),
        format!("{name}-notes"),
        format!("{name}-v1 x"),
        format!("{name}v1"),
        "0123abcd".to_owned(),
        BUNDLED_RESOURCES_DIR_NAME.to_owned(),
    ] {
        assert!(!is_versioned_binary_name(&other), "{other}");
    }
}

/// The binaries other versions left are removed, except one that still
/// runs; nothing else in the directory is touched, and an unversioned
/// binary removes nothing.
#[cfg(unix)]
#[test]
fn remove_old_binaries_keeps_running_and_other_files() {
    let dir = std::env::temp_dir().join(format!(
        "remote-server-old-binaries-{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(dir.join("0123abcd")).unwrap();
    let name = binary_name();
    let current = format!("{name}-v0.9.0");
    let old = [format!("{name}-v0.1.0"), format!("{name}-0.5")];
    let running = format!("{name}-v0.2.0");
    let kept = [
        current.clone(),
        running.clone(),
        name.to_owned(),
        format!("{name}-upload-1234.tar.gz"),
        format!("{name}-v0.3.0.tar.gz"),
        format!("{name}-notes"),
    ];
    for file in old.iter().chain(&kept) {
        fs::write(dir.join(file), "").unwrap();
    }
    fs::create_dir(dir.join(format!("{name}-v0.6.0"))).unwrap();
    std::os::unix::fs::symlink(dir.join(&old[0]), dir.join(format!("{name}-v0.4.0"))).unwrap();
    let running_names = [std::ffi::OsString::from(&running)].into_iter().collect();

    assert!(remove_old_binaries(&dir, name, &running_names).is_empty());
    assert!(
        dir.join(&old[0]).is_file(),
        "an unversioned binary removed {}",
        old[0]
    );

    let mut removed = remove_old_binaries(&dir, &current, &running_names);
    removed.sort();
    let mut expected = old.to_vec();
    expected.sort();
    assert_eq!(removed, expected);
    for file in &old {
        assert!(!dir.join(file).exists(), "{file} was not removed");
    }
    for file in &kept {
        assert!(dir.join(file).is_file(), "{file} was removed");
    }
    assert!(dir.join(format!("{name}-v0.6.0")).is_dir());
    assert!(dir.join(format!("{name}-v0.4.0")).is_symlink());
    assert!(dir.join("0123abcd").is_dir());

    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn install_script_tolerates_tarball_without_resources() {
    let test_root = std::env::temp_dir().join(format!(
        "remote-server-no-resources-install-{}",
        uuid::Uuid::new_v4()
    ));
    let fake_home = test_root.join("home");
    let tar_source = test_root.join("tar-source");
    let tarball = test_root.join("oz.tar.gz");
    fs::create_dir_all(&fake_home).unwrap();
    fs::create_dir_all(&tar_source).unwrap();
    fs::write(
        tar_source.join("oz-test"),
        "#!/usr/bin/env bash\n[ \"$1\" = \"--version\" ]\n",
    )
    .unwrap();

    let tar_output = Command::new("tar")
        .arg("-czf")
        .arg(&tarball)
        .arg("-C")
        .arg(&tar_source)
        .arg("oz-test")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("failed to create test tarball");
    assert!(tar_output.status.success());

    run_install_script_with_tarball(&tarball, &fake_home);

    let resolve_remote_path = |path: String| path.replacen('~', fake_home.to_str().unwrap(), 1);
    let binary = resolve_remote_path(remote_server_binary());
    let resources = resolve_remote_path(remote_server_bundled_resources_dir());
    assert!(fs::metadata(&binary).unwrap().is_file());
    assert!(!std::path::Path::new(&resources).exists());

    fs::remove_dir_all(test_root).unwrap();
}

#[cfg(unix)]
#[test]
fn install_script_tilde_expansion_resolves_correctly() {
    let bash = if std::path::Path::new("/bin/bash").exists() {
        "/bin/bash"
    } else {
        "bash"
    };

    let script = install_script(ChannelState::app_version(), None, None);
    let cutoff = script.find("mkdir -p \"$install_dir\"").expect(
        "install script no longer contains the `mkdir -p \"$install_dir\"` \
         checkpoint this test relies on; update the test alongside the \
         script change",
    );
    let probe = format!(
        "{prefix}\nprintf '%s' \"$install_dir\"\nexit 0\n",
        prefix = &script[..cutoff],
    );

    // Run the probe against a matrix of HOME values. The first is an
    // ordinary path; the second contains `&`, which exercises bash
    // 5.2's patsub_replacement (where it would otherwise expand to
    // the matched `~`).
    let cases = [
        ("/Users/test", "ordinary HOME"),
        (
            "/Users/A&B",
            "HOME with `&` (bash 5.2 patsub_replacement trap)",
        ),
    ];

    for (fake_home, label) in cases {
        let output = Command::new(bash)
            .arg("-c")
            .arg(&probe)
            .env("HOME", fake_home)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("failed to spawn bash");

        assert!(
            output.status.success(),
            "[{label}] bash exited with {:?}: stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr),
        );

        let install_dir = String::from_utf8_lossy(&output.stdout);
        assert!(
            !install_dir.contains('"'),
            "[{label}] install_dir contains literal quote characters \
             (bash 3.2 quote-literal regression): {install_dir:?}",
        );

        // Cross-check against the production layout: tilde must
        // resolve to HOME, so the result equals `remote_server_dir()`
        // with the leading `~` replaced.
        let expected = remote_server_dir().replacen('~', fake_home, 1);
        assert_eq!(
            install_dir, expected,
            "[{label}] install_dir resolved incorrectly",
        );
    }
}

#[test]
fn only_a_plain_path_of_warps_server_directory_is_taken_as_the_official_server() {
    assert_eq!(
        parse_official_server_path(
            "/home/me/.warp/remote-server/oz-v0.2026.11.19.08.02.stable_03\n"
        ),
        Some("/home/me/.warp/remote-server/oz-v0.2026.11.19.08.02.stable_03".to_owned())
    );
    for refused in [
        "",
        "\n",
        "~/.warp/remote-server/oz-1",
        "/home/me/.warp/remote-server/oz-",
        "/home/me/.warp/remote-server/zap-ng-1",
        "/home/me/.zap-ng/remote-server/oz-1",
        "/home/me/.warp/remote-server/oz-1; rm -rf ~",
        "/home/me/.warp/remote-server/oz-$(id)",
        "/home/my dir/.warp/remote-server/oz-1",
    ] {
        assert_eq!(parse_official_server_path(refused), None, "{refused:?}");
    }
}

#[test]
fn the_command_that_finds_the_official_server_changes_nothing() {
    let command = official_server_find_command();
    assert!(command.contains("~/.warp/remote-server/oz-*"));
    for word in ["rm ", "mv ", "chmod", ">>", "> /", "mkdir"] {
        assert!(!command.contains(word), "{word:?} in {command}");
    }
}

/// Runs `script` with `fake_home` as the home directory and returns its exit code.
fn run_in_fake_home(script: &str, fake_home: &std::path::Path) -> Option<i32> {
    command::blocking::Command::new("bash")
        .arg("-c")
        .arg(script)
        .env("HOME", fake_home)
        .stdin(std::process::Stdio::null())
        .output()
        .expect("failed to run the script")
        .status
        .code()
}

#[test]
fn legacy_zap_server_is_found_only_by_its_binary() {
    let fake_home = tempfile::tempdir().unwrap();
    let check = legacy_zap_server_check_command();
    assert_eq!(run_in_fake_home(&check, fake_home.path()), Some(1));

    // ZapNG's own install and Warp's are not the original Zap's.
    for other in [".zap-ng/remote-server/zap-ng-1", ".warp/remote-server/oz-1"] {
        let binary = fake_home.path().join(other);
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        std::fs::write(&binary, "#!/bin/sh\n").unwrap();
    }
    // Neither is its directory without a binary, nor a file there of another name.
    let legacy_dir = fake_home.path().join(".zap/remote-server");
    std::fs::create_dir_all(legacy_dir.join("identity")).unwrap();
    std::fs::write(legacy_dir.join("zap-ossify"), "").unwrap();
    assert_eq!(run_in_fake_home(&check, fake_home.path()), Some(1));

    std::fs::write(legacy_dir.join("zap-oss-v2026.07.09.1"), "#!/bin/sh\n").unwrap();
    assert_eq!(run_in_fake_home(&check, fake_home.path()), Some(0));
    std::fs::remove_file(legacy_dir.join("zap-oss-v2026.07.09.1")).unwrap();
    // A build from source installs it without a version.
    std::fs::write(legacy_dir.join("zap-oss"), "#!/bin/sh\n").unwrap();
    assert_eq!(run_in_fake_home(&check, fake_home.path()), Some(0));
}

#[test]
fn the_command_that_finds_the_legacy_zap_server_changes_nothing() {
    let command = legacy_zap_server_check_command();
    for word in ["rm ", "mv ", "chmod", ">>", "> /", "mkdir", "kill"] {
        assert!(!command.contains(word), "{word:?} in {command}");
    }
}

#[cfg(unix)]
#[test]
fn legacy_zap_server_uninstall_removes_its_install_alone() {
    let fake_home = tempfile::tempdir().unwrap();
    let home = fake_home.path();
    let legacy_dir = home.join(".zap/remote-server");
    std::fs::create_dir_all(legacy_dir.join("identity")).unwrap();
    std::fs::write(legacy_dir.join("zap-oss-v2026.07.09.1"), "#!/bin/sh\n").unwrap();
    // A PID file left behind names a process that is not Zap's daemon: this test itself.
    std::fs::write(
        legacy_dir.join("identity/server.pid"),
        std::process::id().to_string(),
    )
    .unwrap();
    std::fs::write(legacy_dir.join("identity/server-0a1b2c3d.pid"), "not a pid").unwrap();
    let own_binary = home.join(".zap-ng/remote-server/zap-ng-1");
    std::fs::create_dir_all(own_binary.parent().unwrap()).unwrap();
    std::fs::write(&own_binary, "#!/bin/sh\n").unwrap();

    let script = legacy_zap_server_uninstall_script();
    assert_eq!(run_in_fake_home(&script, home), Some(0));
    assert!(!home.join(".zap").exists());
    assert!(own_binary.is_file());
    assert_eq!(
        run_in_fake_home(&legacy_zap_server_check_command(), home),
        Some(1)
    );
    // Nothing to remove is no failure.
    assert_eq!(run_in_fake_home(&script, home), Some(0));
}

#[cfg(unix)]
#[test]
fn legacy_zap_server_uninstall_keeps_what_else_is_in_zaps_directory() {
    let fake_home = tempfile::tempdir().unwrap();
    let home = fake_home.path();
    let legacy_dir = home.join(".zap/remote-server");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    std::fs::write(legacy_dir.join("zap-oss"), "#!/bin/sh\n").unwrap();
    // A Zap installed on the host itself keeps its settings beside the extension.
    std::fs::write(home.join(".zap/settings.toml"), "").unwrap();

    assert_eq!(
        run_in_fake_home(&legacy_zap_server_uninstall_script(), home),
        Some(0)
    );
    assert!(!legacy_dir.exists());
    assert!(home.join(".zap/settings.toml").is_file());
}

#[cfg(unix)]
#[test]
fn legacy_zap_server_uninstall_stops_its_daemon() {
    let fake_home = tempfile::tempdir().unwrap();
    let home = fake_home.path();
    let legacy_dir = home.join(".zap/remote-server");
    std::fs::create_dir_all(legacy_dir.join("identity")).unwrap();
    // A stand-in for the daemon: a program of that directory that keeps running.
    let daemon_binary = legacy_dir.join("zap-oss-v2026.07.09.1");
    std::fs::copy("/bin/sleep", &daemon_binary).unwrap();
    let mut daemon = Command::new(&daemon_binary)
        .arg("600")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    std::fs::write(
        legacy_dir.join("identity/server.pid"),
        daemon.id().to_string(),
    )
    .unwrap();

    let exit_code = run_in_fake_home(&legacy_zap_server_uninstall_script(), home);
    let status = daemon.wait().unwrap();
    assert_eq!(exit_code, Some(0));
    assert!(!status.success(), "the daemon was not stopped: {status:?}");
    assert!(!legacy_dir.exists());
}

#[test]
fn only_a_plain_path_of_zap_ngs_server_directory_is_taken_as_an_installed_server() {
    let dir = remote_server_dir().replacen('~', "/home/me", 1);
    let name = binary_name();
    for taken in [
        format!("{dir}/{name}"),
        format!("{dir}/{name}-2026.07.09.2"),
    ] {
        assert_eq!(
            parse_installed_server_path(&format!("{taken}\n")),
            Some(taken.clone()),
            "{taken:?}"
        );
    }
    for refused in [
        String::new(),
        format!("{dir}/{name}-"),
        format!("{dir}/other-1"),
        format!("{}/{name}-1", "/home/me/.warp/remote-server"),
        format!("{dir}/{name}-1; rm -rf ~"),
        format!("{dir}/{name}-$(id)"),
        remote_server_dir() + "/" + name,
    ] {
        assert_eq!(parse_installed_server_path(&refused), None, "{refused:?}");
    }
}

#[cfg(unix)]
#[test]
fn the_newest_installed_server_that_runs_is_found() {
    use std::os::unix::fs::PermissionsExt;

    let fake_home = tempfile::tempdir().unwrap();
    let dir = std::path::PathBuf::from(remote_server_dir().replacen(
        '~',
        fake_home.path().to_str().unwrap(),
        1,
    ));
    fs::create_dir_all(&dir).unwrap();
    let name = binary_name();
    let write = |file: &str, body: &str, mode: u32| {
        let path = dir.join(file);
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    };
    let runs = write(&format!("{name}-1"), "#!/bin/sh\nexit 0\n", 0o755);
    // Newer, but neither runs.
    std::thread::sleep(std::time::Duration::from_millis(20));
    write(&format!("{name}-2"), "#!/bin/sh\nexit 1\n", 0o755);
    write(
        &format!("{SCP_UPLOAD_TARBALL_NAME}-x"),
        "not a program",
        0o644,
    );

    let output = command::blocking::Command::new("bash")
        .arg("-c")
        .arg(installed_server_find_command())
        .env("HOME", fake_home.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        parse_installed_server_path(&String::from_utf8_lossy(&output.stdout)),
        Some(runs.to_str().unwrap().to_owned())
    );

    fs::remove_file(&runs).unwrap();
    let none = run_in_fake_home(&installed_server_find_command(), fake_home.path());
    assert_eq!(none, Some(1));
}
