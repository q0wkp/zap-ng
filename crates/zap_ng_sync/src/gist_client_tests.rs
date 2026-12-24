// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use http_client::proxy::client_builder;
use http_client::proxy::test_util::{assert_follows_the_setting, install_crypto_provider};

use super::*;

#[test]
fn test_auth_header_github() {
    let header = GistClient::auth_header(SyncPlatform::GitHub, "mytoken");
    assert_eq!(header, "Bearer mytoken");
}

#[test]
fn test_auth_header_gitee() {
    let header = GistClient::auth_header(SyncPlatform::Gitee, "mytoken");
    assert_eq!(header, "token mytoken");
}

#[tokio::test]
#[allow(
    clippy::disallowed_methods,
    reason = "a client of tests, which sends nothing"
)]
async fn test_empty_token_returns_no_token_error() {
    // 测试环境下 rustls 默认 provider 未安装,先安装(忽略重复安装失败)
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = GistClient::new(reqwest::Client::builder().no_proxy());
    // validate_token / find_gist / create_gist / update_gist / get_gist_content 应当在 token 为空时立即返回 NoToken,不发起任何 HTTP 请求
    for platform in [SyncPlatform::GitHub, SyncPlatform::Gitee] {
        let r = client.validate_token(platform, "").await;
        assert!(
            matches!(r, Err(GistClientError::NoToken)),
            "validate_token 空 token"
        );
        let r = client.find_gist(platform, "").await;
        assert!(
            matches!(r, Err(GistClientError::NoToken)),
            "find_gist 空 token"
        );
        let r = client.create_gist(platform, "", "{}").await;
        assert!(
            matches!(r, Err(GistClientError::NoToken)),
            "create_gist 空 token"
        );
        let r = client.update_gist(platform, "", "x", "{}").await;
        assert!(
            matches!(r, Err(GistClientError::NoToken)),
            "update_gist 空 token"
        );
        let r = client.get_gist_content(platform, "", "x").await;
        assert!(
            matches!(r, Err(GistClientError::NoToken)),
            "get_gist_content 空 token"
        );
    }
}

fn entry(id: &str, description: Option<&str>) -> GistEntry {
    GistEntry {
        id: id.to_owned(),
        description: description.map(str::to_owned),
    }
}

#[test]
fn our_own_gist_comes_before_the_one_to_take_over() {
    let gists = [
        entry("a", None),
        entry("b", Some(ZAP_GIST.description)),
        entry("c", Some("ZAP_NG_CONFIG")),
    ];
    assert_eq!(
        pick_gist(&gists, Some(ZAP_GIST)),
        Picked::Ours("c".to_owned())
    );
    assert_eq!(
        pick_gist(&gists[..2], Some(ZAP_GIST)),
        Picked::Theirs("b".to_owned())
    );
    // Without the request to take one over, another program's gist is not ours.
    assert_eq!(pick_gist(&gists[..2], None), Picked::Neither);
    assert_eq!(pick_gist(&gists[..1], Some(ZAP_GIST)), Picked::Neither);
}

#[test]
fn taking_a_gist_over_gives_it_our_names() {
    assert_eq!(
        adoption_body(SyncPlatform::GitHub, ZAP_GIST, ""),
        serde_json::json!({
            "description": "ZAP_NG_CONFIG",
            "files": { "zap_config.json": { "filename": "zap_ng_config.json" } }
        })
    );
    assert_eq!(
        adoption_body(SyncPlatform::Gitee, ZAP_GIST, "data"),
        serde_json::json!({
            "description": "ZAP_NG_CONFIG",
            "files": { "zap_ng_config.json": { "content": "data" } }
        })
    );
}

#[tokio::test]
async fn the_client_follows_the_proxy_setting() {
    install_crypto_provider();
    assert_follows_the_setting(async |url| {
        // Made for each task, as in the application.
        let client = GistClient::new(client_builder());
        let _ = client.client.get(url).send().await;
    })
    .await;
}
