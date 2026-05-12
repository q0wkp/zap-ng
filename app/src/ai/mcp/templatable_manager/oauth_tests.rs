// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use rmcp::transport::auth::OAuthTokenResponse;

use super::*;

/// Builds a minimal `OAuthTokenResponse` for tests, optionally with a refresh token.
fn make_test_token_response(refresh_token: Option<&str>) -> OAuthTokenResponse {
    let mut json = serde_json::json!({
        "access_token": "test_access_token",
        "token_type": "bearer",
        "expires_in": 3600,
    });
    if let Some(rt) = refresh_token {
        json["refresh_token"] = serde_json::Value::String(rt.to_string());
    }
    serde_json::from_value(json).expect("OAuthTokenResponse deserialization")
}

/// Constructs a fresh `PersistingCredentialStore` plus the receiver side of its
/// persist channel so tests can observe what would be written to secure storage.
fn make_test_store(
    client_secret: Option<String>,
) -> (
    PersistingCredentialStore,
    async_channel::Receiver<PersistedCredentials>,
) {
    let (tx, rx) = async_channel::unbounded();
    let store = PersistingCredentialStore {
        inner: InMemoryCredentialStore::new(),
        client_secret,
        persist_tx: tx,
    };
    (store, rx)
}

#[test]
fn persisted_credentials_round_trip_through_serde_preserves_received_at() {
    let original = PersistedCredentials {
        client_id: "client-abc".to_string(),
        client_secret: Some("shh".to_string()),
        token_response: make_test_token_response(Some("refresh-1")),
        token_received_at: Some(1_700_000_000),
    };

    let json = serde_json::to_string(&original).expect("serialize");
    let parsed: PersistedCredentials = serde_json::from_str(&json).expect("deserialize");

    assert_eq!(parsed.client_id, original.client_id);
    assert_eq!(parsed.client_secret, original.client_secret);
    assert_eq!(parsed.token_received_at, Some(1_700_000_000));
}

/// Backward compatibility: credentials persisted by older Warp versions do not
/// have the `token_received_at` field. Deserializing them must succeed and
/// default to `None` so the next refresh can populate it. Failing this test
/// would mean every existing user loses their MCP OAuth tokens on upgrade.
#[test]
fn persisted_credentials_deserializes_legacy_format_without_received_at() {
    // Legacy format: no `token_received_at` field.
    let legacy_json = r#"{
        "client_id": "client-abc",
        "client_secret": null,
        "token_response": {
            "access_token": "old_access",
            "token_type": "bearer",
            "expires_in": 3600,
            "refresh_token": "old_refresh"
        }
    }"#;

    let parsed: PersistedCredentials =
        serde_json::from_str(legacy_json).expect("legacy format must deserialize");

    assert_eq!(parsed.client_id, "client-abc");
    assert_eq!(parsed.token_received_at, None);
}

/// Regression test for #8863. When rmcp persists refreshed credentials via
/// `CredentialStore::save`, the `token_received_at` must be forwarded into
/// the channel so the persisted (secure-storage) representation can stamp
/// it. Without this, a restart would lose the timestamp and rmcp's
/// pre-emptive refresh check would be permanently disabled for the cached
/// session.
#[tokio::test]
async fn save_forwards_token_received_at_to_persist_channel() {
    let (store, rx) = make_test_store(Some("client_secret_xyz".to_string()));

    let credentials = StoredCredentials {
        client_id: "client-id".to_string(),
        token_response: Some(make_test_token_response(Some("refresh-1"))),
        granted_scopes: Vec::new(),
        token_received_at: Some(1_700_000_500),
    };

    store.save(credentials).await.expect("save succeeds");

    let persisted = rx.try_recv().expect("persist channel received credentials");
    assert_eq!(persisted.token_received_at, Some(1_700_000_500));
    assert_eq!(persisted.client_id, "client-id");
    assert_eq!(
        persisted.client_secret.as_deref(),
        Some("client_secret_xyz")
    );
}

/// Defensive: if rmcp ever calls `save` without a `token_received_at`
/// (e.g., during initial credential set-up before refresh), we must
/// propagate `None` rather than silently substituting a value.
#[tokio::test]
async fn save_forwards_none_when_received_at_is_none() {
    let (store, rx) = make_test_store(None);

    let credentials = StoredCredentials {
        client_id: "c".to_string(),
        token_response: Some(make_test_token_response(None)),
        granted_scopes: Vec::new(),
        token_received_at: None,
    };

    store.save(credentials).await.expect("save succeeds");

    let persisted = rx.try_recv().expect("persist channel received credentials");
    assert_eq!(persisted.token_received_at, None);
}

/// `save` only forwards a credentials snapshot to the persist channel when
/// `token_response` is `Some`. This guards the existing branch from regression.
#[tokio::test]
async fn save_skips_persist_when_token_response_absent() {
    let (store, rx) = make_test_store(None);

    let credentials = StoredCredentials {
        client_id: "c".to_string(),
        token_response: None,
        granted_scopes: Vec::new(),
        token_received_at: Some(1_700_000_500),
    };

    store.save(credentials).await.expect("save succeeds");

    assert!(
        rx.try_recv().is_err(),
        "no PersistedCredentials should be sent when token_response is absent"
    );
}

/// The carry-forward of refresh tokens (when the OAuth server omits one
/// from a refresh response) must not interfere with `token_received_at`
/// propagation. Tests both behaviors in one save: the new credentials get
/// the prior refresh token AND the new `token_received_at`.
#[tokio::test]
async fn save_carries_forward_refresh_token_and_preserves_received_at() {
    let (store, rx) = make_test_store(None);

    // Seed the inner store with prior credentials that have a refresh token.
    store
        .inner
        .save(StoredCredentials {
            client_id: "c".to_string(),
            token_response: Some(make_test_token_response(Some("prior-refresh-token"))),
            granted_scopes: Vec::new(),
            token_received_at: Some(1_699_000_000),
        })
        .await
        .expect("seed succeeds");

    // Now save NEW credentials that omit a refresh token, simulating a
    // refresh response from a server that does not rotate refresh tokens.
    let new_credentials = StoredCredentials {
        client_id: "c".to_string(),
        token_response: Some(make_test_token_response(None)),
        granted_scopes: Vec::new(),
        token_received_at: Some(1_700_000_500),
    };

    store.save(new_credentials).await.expect("save succeeds");

    let persisted = rx.try_recv().expect("persist channel received credentials");
    assert_eq!(
        persisted.token_received_at,
        Some(1_700_000_500),
        "newer received_at preserved"
    );
    assert_eq!(
        persisted
            .token_response
            .refresh_token()
            .map(|rt| rt.secret().to_string()),
        Some("prior-refresh-token".to_string()),
        "prior refresh token carried forward"
    );
}

/// `now_epoch_secs` returns a non-zero monotonic-ish value. Sanity check
/// that the helper does what it claims and matches rmcp's own clock domain.
#[test]
fn now_epoch_secs_returns_recent_unix_time() {
    let now = now_epoch_secs();
    // Sanity: any timestamp produced by the running test process must be
    // after the OSS-release date (2026-04-28) and before the year 2200.
    assert!(now > 1_745_000_000, "epoch seconds must be a real time");
    assert!(
        now < 7_258_118_400,
        "epoch seconds must be before year 2200"
    );
}
