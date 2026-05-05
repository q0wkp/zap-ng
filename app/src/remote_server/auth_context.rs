// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use std::sync::Arc;

use remote_server::auth::RemoteServerAuthContext;
use zap_ng_ui::r#async::BoxFuture;

use crate::auth::AuthState;

/// 构造给 remote-server 模块使用的 auth context。
///
/// ZapNG Wave 3-1:`AuthClient` trait 已物理删。Bearer token 来源改为直接读取
/// `AuthState::get_access_token_ignoring_validity()`(在 ZapNG 路径下仅在用户挂了
/// BYOP API key 时返回 `Some`,其余永远 `None`)。
///
/// `crash_reporting_enabled` is the user's current privacy preference, which the
/// `Initialize` handshake passes on to the daemon.
pub fn server_api_auth_context(
    auth_state: Arc<AuthState>,
    crash_reporting_enabled: bool,
) -> RemoteServerAuthContext {
    let token_auth_state = auth_state.clone();
    let identity_auth_state = auth_state;

    RemoteServerAuthContext::new(
        move || -> BoxFuture<'static, Option<String>> {
            let token = token_auth_state.get_access_token_ignoring_validity();
            Box::pin(async move { token })
        },
        move || remote_server_identity_key(&identity_auth_state),
        crash_reporting_enabled,
    )
}

fn remote_server_identity_key(auth_state: &AuthState) -> String {
    // ZapNG 不再区分匿名 / 已登录身份,统一用 `user_id()`(本地测试 UID)。
    auth_state
        .user_id()
        .map(|uid| uid.as_string())
        .unwrap_or_else(|| auth_state.anonymous_id())
}
