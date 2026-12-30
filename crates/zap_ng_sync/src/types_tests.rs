// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn test_sync_platform_base_url() {
    assert_eq!(SyncPlatform::GitHub.base_url(), "https://api.github.com");
    assert_eq!(SyncPlatform::Gitee.base_url(), "https://gitee.com/api/v5");
}

#[test]
fn test_sync_platform_label() {
    assert_eq!(SyncPlatform::GitHub.label(), "GitHub");
    assert_eq!(SyncPlatform::Gitee.label(), "Gitee");
}

#[test]
fn test_sync_platform_to_db_str() {
    assert_eq!(SyncPlatform::GitHub.to_db_str(), "github");
    assert_eq!(SyncPlatform::Gitee.to_db_str(), "gitee");
    assert_eq!(SyncPlatform::DriveStorage.to_db_str(), "drive_storage");
}

#[test]
fn test_sync_platform_equality() {
    assert_eq!(SyncPlatform::GitHub, SyncPlatform::GitHub);
    assert_ne!(SyncPlatform::GitHub, SyncPlatform::Gitee);
}

#[test]
fn test_sync_data_serialization() {
    let mut sections = serde_json::Map::new();
    sections.insert("ssh".to_string(), serde_json::json!({"nodes": []}));
    let data = SyncData {
        version: 42,
        synced_at: "2026-01-01T00:00:00Z".to_string(),
        sections,
    };
    let json = serde_json::to_string(&data).unwrap();
    let parsed: SyncData = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.version, 42);
    assert_eq!(parsed.synced_at, "2026-01-01T00:00:00Z");
    assert!(parsed.sections.contains_key("ssh"));
}

#[test]
fn test_sync_data_empty_sections() {
    let data = SyncData {
        version: 0,
        synced_at: String::new(),
        sections: serde_json::Map::new(),
    };
    let json = serde_json::to_string(&data).unwrap();
    let parsed: SyncData = serde_json::from_str(&json).unwrap();
    assert!(parsed.sections.is_empty());
}

#[test]
fn test_gist_entry_deserialization() {
    let json = r#"{"id":"abc123","description":"ZAP_NG_CONFIG"}"#;
    let entry: GistEntry = serde_json::from_str(json).unwrap();
    assert_eq!(entry.id, "abc123");
    assert_eq!(entry.description, Some("ZAP_NG_CONFIG".to_string()));
}

#[test]
fn test_gist_entry_null_description() {
    let json = r#"{"id":"abc123","description":null}"#;
    let entry: GistEntry = serde_json::from_str(json).unwrap();
    assert_eq!(entry.id, "abc123");
    assert_eq!(entry.description, None);
}

#[test]
fn test_gist_detail_deserialization() {
    let json = r#"{"id":"gist1","files":{}}"#;
    let detail: GistDetail = serde_json::from_str(json).unwrap();
    assert_eq!(detail.id, "gist1");
    assert!(detail.files.is_empty());
}

#[test]
fn test_sync_engine_error_display() {
    let err = SyncEngineError::Crypto("bad key".to_string());
    assert_eq!(format!("{err}"), "Encryption error: bad key");

    let err = SyncEngineError::Gist("not found".to_string());
    assert_eq!(format!("{err}"), "Gist error: not found");

    let err = SyncEngineError::Provider("db fail".to_string());
    assert_eq!(format!("{err}"), "Data provider error: db fail");

    let err = SyncEngineError::Serialization("parse err".to_string());
    assert_eq!(format!("{err}"), "Serialization error: parse err");

    let err = SyncEngineError::VersionStore("io err".to_string());
    assert_eq!(format!("{err}"), "Version store error: io err");
}
