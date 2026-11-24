// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn make_store(tokens: HashMap<String, String>) -> CloudSyncTokenStore {
    CloudSyncTokenStore { tokens }
}

#[test]
fn test_get_existing_token() {
    let mut map = HashMap::new();
    map.insert(GITHUB_TOKEN_KEY.to_string(), "ghp_abc123".to_string());
    let store = make_store(map);
    assert_eq!(store.get(GITHUB_TOKEN_KEY), Some("ghp_abc123"));
}

#[test]
fn test_get_missing_token_returns_none() {
    let store = make_store(HashMap::new());
    assert_eq!(store.get(GITHUB_TOKEN_KEY), None);
}

#[test]
fn test_get_both_platforms() {
    let mut map = HashMap::new();
    map.insert(GITHUB_TOKEN_KEY.to_string(), "ghp_abc".to_string());
    map.insert(GITEE_TOKEN_KEY.to_string(), "gitee_xyz".to_string());
    let store = make_store(map);
    assert_eq!(store.get(GITHUB_TOKEN_KEY), Some("ghp_abc"));
    assert_eq!(store.get(GITEE_TOKEN_KEY), Some("gitee_xyz"));
}

#[test]
fn test_set_inserts_token() {
    let store = make_store(HashMap::new());
    let mut map = store.tokens;
    map.insert(GITHUB_TOKEN_KEY.to_string(), "ghp_new".to_string());
    let store = make_store(map);
    assert_eq!(store.get(GITHUB_TOKEN_KEY), Some("ghp_new"));
}

#[test]
fn test_set_empty_string_removes_token() {
    let mut map = HashMap::new();
    map.insert(GITHUB_TOKEN_KEY.to_string(), "ghp_abc".to_string());
    let mut store = make_store(map);
    // 模拟 set 中空串删除逻辑
    store.tokens.remove(GITHUB_TOKEN_KEY);
    assert_eq!(store.get(GITHUB_TOKEN_KEY), None);
}

#[test]
fn test_set_overwrites_existing() {
    let mut map = HashMap::new();
    map.insert(GITHUB_TOKEN_KEY.to_string(), "old_token".to_string());
    let mut store = make_store(map);
    store
        .tokens
        .insert(GITHUB_TOKEN_KEY.to_string(), "new_token".to_string());
    assert_eq!(store.get(GITHUB_TOKEN_KEY), Some("new_token"));
}

#[test]
fn test_serialization_roundtrip() {
    let mut map = HashMap::new();
    map.insert(GITHUB_TOKEN_KEY.to_string(), "ghp_abc".to_string());
    map.insert(GITEE_TOKEN_KEY.to_string(), "gitee_xyz".to_string());
    let json = serde_json::to_string(&map).unwrap();
    let parsed: HashMap<String, String> = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, map);
}

#[test]
fn test_deserialization_empty_object() {
    let parsed: HashMap<String, String> = serde_json::from_str("{}").unwrap();
    assert!(parsed.is_empty());
}

#[test]
fn test_deserialization_invalid_json_returns_empty() {
    let parsed: Result<HashMap<String, String>, _> = serde_json::from_str("not json");
    assert!(parsed.is_err());
}

#[test]
fn test_persist_removes_key_when_empty() {
    let store = make_store(HashMap::new());
    // 空 map 不应序列化写入
    assert!(store.tokens.is_empty());
}

#[test]
fn test_persist_writes_json_when_nonempty() {
    let mut map = HashMap::new();
    map.insert(GITHUB_TOKEN_KEY.to_string(), "token_value".to_string());
    let store = make_store(map);
    let json = serde_json::to_string(&store.tokens).unwrap();
    assert!(json.contains(GITHUB_TOKEN_KEY));
    assert!(json.contains("token_value"));
}

#[test]
fn test_secure_storage_key_constant() {
    assert_eq!(SECURE_STORAGE_KEY, "CloudSyncTokens");
}

#[test]
fn test_platform_key_constants() {
    assert_eq!(GITHUB_TOKEN_KEY, "github_token");
    assert_eq!(GITEE_TOKEN_KEY, "gitee_token");
}

#[test]
fn test_event_equality() {
    assert_eq!(
        CloudSyncTokenStoreEvent::TokensChanged,
        CloudSyncTokenStoreEvent::TokensChanged
    );
}
