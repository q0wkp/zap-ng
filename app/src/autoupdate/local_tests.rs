// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::path::PathBuf;

use super::*;

#[test]
fn source_tells_addresses_from_paths() {
    assert_eq!(
        Source::parse(" https://example.com/a/zap-ng-1-macos-aarch64.dmg "),
        Some(Source::Url(
            "https://example.com/a/zap-ng-1-macos-aarch64.dmg".to_owned()
        ))
    );
    assert_eq!(
        Source::parse("file:///tmp/x.dmg"),
        Some(Source::File(PathBuf::from("/tmp/x.dmg")))
    );
    assert_eq!(
        Source::parse("/tmp/x.dmg"),
        Some(Source::File(PathBuf::from("/tmp/x.dmg")))
    );
    assert_eq!(Source::parse("   "), None);
}

#[test]
fn file_name_leaves_out_the_query() {
    assert_eq!(
        Source::Url("http://host:8000/dist/ZapNG.dmg?x=1".to_owned()).file_name(),
        "ZapNG.dmg"
    );
    assert_eq!(
        Source::File(PathBuf::from("/a/b/zap-ng.AppImage")).file_name(),
        "zap-ng.AppImage"
    );
}

#[test]
fn version_comes_from_the_release_name() {
    let extension = package_extension();
    assert_eq!(
        version_in_name(&format!(
            "zap-ng-2026.12.04.2-dev.13-macos-aarch64{extension}"
        )),
        "2026.12.04.2-dev.13"
    );
    assert_eq!(
        version_in_name(&format!("zap-ng-2026.12.05.1-linux-x86_64{extension}")),
        "2026.12.05.1"
    );
    assert_eq!(version_in_name(&format!("ZapNG{extension}")), "ZapNG");
}

#[test]
fn check_says_what_is_missing_or_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("zap-ng-1-macos-aarch64.dmg");
    std::fs::write(&package, b"package").unwrap();
    let name = "zap-ng-1-macos-aarch64.dmg";

    let error = check(&package, name, None, None).unwrap_err();
    assert!(error.contains(".sha256"), "{error}");
    let checksum = format!("{}  {name}\n", "0".repeat(64));
    let error = check(&package, name, Some(&checksum), None).unwrap_err();
    assert!(error.contains(".sha256.asc"), "{error}");
    // A signature that is not the release's.
    let error = check(&package, name, Some(&checksum), Some("not a signature")).unwrap_err();
    assert!(!error.is_empty());
}
