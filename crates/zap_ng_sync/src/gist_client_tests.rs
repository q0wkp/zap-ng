// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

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
async fn test_empty_token_returns_no_token_error() {
    // 测试环境下 rustls 默认 provider 未安装,先安装(忽略重复安装失败)
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = GistClient::new();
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
