// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

//! Gist API 客户端
//!
// author: logic
// date: 2026-05-24

use std::time::Duration;

use reqwest::{Client, ClientBuilder};
use serde_json::json;
use thiserror::Error;

use crate::types::{GistDetail, GistEntry, SyncPlatform};

const GIST_DESCRIPTION: &str = "ZAP_NG_CONFIG";
const GIST_FILENAME: &str = "zap_ng_config.json";
/// HTTP 整体请求超时（含 connect + read），避免网络挂起让 UI 永远卡在 Syncing
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// find_gist 翻页上限。100/page,上限 20 页 = 2000 个 gist 已远超任何正常用户需要;
/// 超过则提早返回 None,避免 API 分页 quirk 引起死循环 / 触发 rate limit
const FIND_GIST_MAX_PAGES: u32 = 20;

/// The description and the file name a program gives the gist it keeps its data in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GistNames {
    pub description: &'static str,
    pub filename: &'static str,
}

/// The gist the original Zap kept its data in.
pub const ZAP_GIST: GistNames = GistNames {
    description: "ZAP_CONFIG",
    filename: "zap_config.json",
};

/// How the gist of the program we take over from becomes ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takeover {
    /// The gist itself gets our description and file name. The other program no longer finds
    /// it.
    Rename,
    /// A gist of our own is made with its content. The other program keeps its gist.
    Copy,
}

/// What a page of the account's gists holds for us.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Picked {
    /// Our own gist.
    Ours(String),
    /// The gist of the program we take over from, to be made ours.
    Theirs(String),
    Neither,
}

pub(crate) fn pick_gist(gists: &[GistEntry], adopt: Option<GistNames>) -> Picked {
    let with = |description: &str| {
        gists
            .iter()
            .find(|gist| gist.description.as_deref() == Some(description))
            .map(|gist| gist.id.clone())
    };
    if let Some(id) = with(GIST_DESCRIPTION) {
        return Picked::Ours(id);
    }
    match adopt.and_then(|names| with(names.description)) {
        Some(id) => Picked::Theirs(id),
        None => Picked::Neither,
    }
}

/// The request that makes another program's gist ours: it gets our description, and its file
/// our file's name. GitHub renames a file; Gitee's API has no rename, so there our file is
/// written beside the old one with the old one's `content`.
pub(crate) fn adoption_body(
    platform: SyncPlatform,
    names: GistNames,
    content: &str,
) -> serde_json::Value {
    match platform {
        SyncPlatform::GitHub | SyncPlatform::DriveStorage => json!({
            "description": GIST_DESCRIPTION,
            "files": { names.filename: { "filename": GIST_FILENAME } }
        }),
        SyncPlatform::Gitee => json!({
            "description": GIST_DESCRIPTION,
            "files": { GIST_FILENAME: { "content": content } }
        }),
    }
}

/// Gist API 客户端错误
#[derive(Debug, Error)]
pub enum GistClientError {
    #[error("Network request failed: {0}")]
    Request(#[from] reqwest::Error),
    #[error("Gist not found")]
    NotFound,
    #[error("Token is not configured")]
    NoToken,
    #[error("API error: {status} {body}")]
    Api { status: u16, body: String },
    #[error("{0}")]
    Store(String),
}

/// Gist 操作 trait，支持真实客户端和测试 mock
pub trait GistOps: Send + Sync {
    /// 验证 Token 是否有效，返回用户名
    fn validate_token(
        &self,
        platform: SyncPlatform,
        token: String,
    ) -> impl std::future::Future<Output = Result<String, GistClientError>> + Send;

    /// 查找 description 为 ZAP_NG_CONFIG 的 Gist
    fn find_gist(
        &self,
        platform: SyncPlatform,
        token: String,
    ) -> impl std::future::Future<Output = Result<Option<String>, GistClientError>> + Send;

    /// 创建新 Gist
    fn create_gist(
        &self,
        platform: SyncPlatform,
        token: String,
        content: String,
    ) -> impl std::future::Future<Output = Result<String, GistClientError>> + Send;

    /// 更新已有 Gist
    fn update_gist(
        &self,
        platform: SyncPlatform,
        token: String,
        gist_id: String,
        content: String,
    ) -> impl std::future::Future<Output = Result<(), GistClientError>> + Send;

    /// 获取 Gist 文件内容
    fn get_gist_content(
        &self,
        platform: SyncPlatform,
        token: String,
        gist_id: String,
    ) -> impl std::future::Future<Output = Result<String, GistClientError>> + Send;
}

/// Gist API 客户端，支持 GitHub 和 Gitee
pub struct GistClient {
    client: Client,
    /// The gist of another program we take over when we have none yet, and how.
    takeover: Option<(GistNames, Takeover)>,
}

impl GistClient {
    /// 创建新的 GistClient 实例。`http` carries what holds for every connection of the application,
    /// its proxy above all.
    /// build 失败属于不可恢复的运行时错误（TLS backend 初始化失败等),宁可 panic
    /// 也不要静默回退到无 user-agent 的 Client::default() — GitHub 强制要求 UA。
    pub fn new(http: ClientBuilder) -> Self {
        let client = http
            .user_agent("ZapNG-Terminal")
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .expect("failed to build reqwest client for GistClient");
        Self {
            client,
            takeover: None,
        }
    }

    /// Makes the client take over the gist `names` describes when the account has none of ours:
    /// what was synced there is ours from then on. For the first sync after an import, when the
    /// user chose this.
    pub fn taking_over(mut self, names: GistNames, how: Takeover) -> Self {
        self.takeover = Some((names, how));
        self
    }

    /// 构建认证头，GitHub 用 Bearer，Gitee 用 token 前缀
    fn auth_header(platform: SyncPlatform, token: &str) -> String {
        match platform {
            SyncPlatform::GitHub | SyncPlatform::DriveStorage => format!("Bearer {token}"),
            SyncPlatform::Gitee => format!("token {token}"),
        }
    }

    /// 验证 Token 是否有效，返回用户名
    pub async fn validate_token(
        &self,
        platform: SyncPlatform,
        token: &str,
    ) -> Result<String, GistClientError> {
        if token.is_empty() {
            return Err(GistClientError::NoToken);
        }
        let url = format!("{}/user", platform.base_url());
        let resp = self
            .client
            .get(&url)
            .header("Authorization", Self::auth_header(platform, token))
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(GistClientError::Api {
                status: resp.status().as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }

        let user: serde_json::Value = resp.json().await?;
        // 真实成功响应必须含 login 字段;若不含说明响应不是预期的 GitHub/Gitee
        // /user(可能是 SSO 拦截页 / 代理伪造 200),不能误判为验证通过
        let login = user["login"].as_str().ok_or_else(|| GistClientError::Api {
            status: 200,
            body: "The response is missing the login field; the token was not actually validated"
                .to_string(),
        })?;
        Ok(login.to_string())
    }

    /// 查找 description 为 ZAP_NG_CONFIG 的 Gist，返回其 ID
    pub async fn find_gist(
        &self,
        platform: SyncPlatform,
        token: &str,
    ) -> Result<Option<String>, GistClientError> {
        if token.is_empty() {
            return Err(GistClientError::NoToken);
        }
        let base_url = platform.base_url();

        let mut theirs: Option<String> = None;
        for page in 1..=FIND_GIST_MAX_PAGES {
            let url = format!("{base_url}/gists?page={page}&per_page=100");
            let resp = self
                .client
                .get(&url)
                .header("Authorization", Self::auth_header(platform, token))
                .send()
                .await?;

            if !resp.status().is_success() {
                return Err(GistClientError::Api {
                    status: resp.status().as_u16(),
                    body: resp.text().await.unwrap_or_default(),
                });
            }

            let gists: Vec<GistEntry> = resp.json().await?;

            if gists.is_empty() {
                return match theirs {
                    Some(gist_id) => self.take_over(platform, token, gist_id).await,
                    None => Ok(None),
                };
            }

            match pick_gist(&gists, self.takeover.map(|(names, _)| names)) {
                Picked::Ours(id) => return Ok(Some(id)),
                // Ours may still be on a later page.
                Picked::Theirs(id) => theirs = theirs.or(Some(id)),
                Picked::Neither => {}
            }
        }

        // 超过 MAX_PAGES 仍未找到,视作不存在 — 上层会触发 create_gist
        log::warn!(
            "find_gist: 已翻 {FIND_GIST_MAX_PAGES} 页仍未找到 {GIST_DESCRIPTION},放弃以避免死循环 / rate limit"
        );
        if let Some(gist_id) = theirs {
            return self.take_over(platform, token, gist_id).await;
        }
        Ok(None)
    }

    /// Makes the other program's gist ours the way that was chosen, and returns our gist's id.
    async fn take_over(
        &self,
        platform: SyncPlatform,
        token: &str,
        gist_id: String,
    ) -> Result<Option<String>, GistClientError> {
        match self.takeover {
            Some((names, Takeover::Rename)) => {
                self.adopt_gist(platform, token, &gist_id, names).await?;
                Ok(Some(gist_id))
            }
            Some((names, Takeover::Copy)) => {
                let content = self
                    .get_file_content(platform, token, &gist_id, names.filename)
                    .await?;
                let ours = self.create_gist(platform, token, &content).await?;
                log::info!(
                    "Copied the gist {gist_id} ({}) to {ours}",
                    names.description
                );
                Ok(Some(ours))
            }
            None => Ok(None),
        }
    }

    /// Gives the gist of another program our description and file name.
    async fn adopt_gist(
        &self,
        platform: SyncPlatform,
        token: &str,
        gist_id: &str,
        names: GistNames,
    ) -> Result<(), GistClientError> {
        let content = match platform {
            SyncPlatform::GitHub | SyncPlatform::DriveStorage => String::new(),
            SyncPlatform::Gitee => {
                self.get_file_content(platform, token, gist_id, names.filename)
                    .await?
            }
        };
        let url = format!("{}/gists/{gist_id}", platform.base_url());
        let resp = self
            .client
            .patch(&url)
            .header("Authorization", Self::auth_header(platform, token))
            .json(&adoption_body(platform, names, &content))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(GistClientError::Api {
                status: resp.status().as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        log::info!("Took over the gist {gist_id} ({})", names.description);
        Ok(())
    }

    /// 创建新 Gist
    pub async fn create_gist(
        &self,
        platform: SyncPlatform,
        token: &str,
        content: &str,
    ) -> Result<String, GistClientError> {
        if token.is_empty() {
            return Err(GistClientError::NoToken);
        }
        let url = format!("{}/gists", platform.base_url());
        let body = json!({
            "description": GIST_DESCRIPTION,
            "public": false,
            "files": {
                GIST_FILENAME: {
                    "content": content
                }
            }
        });
        let resp = self
            .client
            .post(&url)
            .header("Authorization", Self::auth_header(platform, token))
            .json(&body)
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(GistClientError::Api {
                status: resp.status().as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }

        let detail: GistDetail = resp.json().await?;
        Ok(detail.id)
    }

    /// 更新已有 Gist
    pub async fn update_gist(
        &self,
        platform: SyncPlatform,
        token: &str,
        gist_id: &str,
        content: &str,
    ) -> Result<(), GistClientError> {
        if token.is_empty() {
            return Err(GistClientError::NoToken);
        }
        let url = format!("{}/gists/{gist_id}", platform.base_url());
        let body = json!({
            "description": GIST_DESCRIPTION,
            "files": {
                GIST_FILENAME: {
                    "content": content
                }
            }
        });
        let resp = self
            .client
            .patch(&url)
            .header("Authorization", Self::auth_header(platform, token))
            .json(&body)
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(GistClientError::Api {
                status: resp.status().as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }

        Ok(())
    }

    /// 获取 Gist 文件内容，自动处理截断
    pub async fn get_gist_content(
        &self,
        platform: SyncPlatform,
        token: &str,
        gist_id: &str,
    ) -> Result<String, GistClientError> {
        self.get_file_content(platform, token, gist_id, GIST_FILENAME)
            .await
    }

    /// The content of one file of a gist, whole also where the API cut it short.
    async fn get_file_content(
        &self,
        platform: SyncPlatform,
        token: &str,
        gist_id: &str,
        filename: &str,
    ) -> Result<String, GistClientError> {
        if token.is_empty() {
            return Err(GistClientError::NoToken);
        }
        let url = format!("{}/gists/{gist_id}", platform.base_url());
        let resp = self
            .client
            .get(&url)
            .header("Authorization", Self::auth_header(platform, token))
            .send()
            .await?;

        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(GistClientError::NotFound);
        }
        if !resp.status().is_success() {
            return Err(GistClientError::Api {
                status: resp.status().as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }

        let detail: serde_json::Value = resp.json().await?;
        let file_obj = &detail["files"][filename];

        if file_obj["truncated"].as_bool() == Some(true) {
            let raw_url = file_obj["raw_url"]
                .as_str()
                .ok_or(GistClientError::NotFound)?;
            let raw_resp = self
                .client
                .get(raw_url)
                .header("Authorization", Self::auth_header(platform, token))
                .send()
                .await?;
            if !raw_resp.status().is_success() {
                return Err(GistClientError::Api {
                    status: raw_resp.status().as_u16(),
                    body: raw_resp.text().await.unwrap_or_default(),
                });
            }
            Ok(raw_resp.text().await?)
        } else {
            let content = file_obj["content"]
                .as_str()
                .ok_or(GistClientError::NotFound)?;
            Ok(content.to_string())
        }
    }
}

impl GistOps for GistClient {
    async fn validate_token(
        &self,
        platform: SyncPlatform,
        token: String,
    ) -> Result<String, GistClientError> {
        self.validate_token(platform, &token).await
    }

    async fn find_gist(
        &self,
        platform: SyncPlatform,
        token: String,
    ) -> Result<Option<String>, GistClientError> {
        self.find_gist(platform, &token).await
    }

    async fn create_gist(
        &self,
        platform: SyncPlatform,
        token: String,
        content: String,
    ) -> Result<String, GistClientError> {
        self.create_gist(platform, &token, &content).await
    }

    async fn update_gist(
        &self,
        platform: SyncPlatform,
        token: String,
        gist_id: String,
        content: String,
    ) -> Result<(), GistClientError> {
        self.update_gist(platform, &token, &gist_id, &content).await
    }

    async fn get_gist_content(
        &self,
        platform: SyncPlatform,
        token: String,
        gist_id: String,
    ) -> Result<String, GistClientError> {
        self.get_gist_content(platform, &token, &gist_id).await
    }
}

#[cfg(test)]
#[path = "gist_client_tests.rs"]
mod tests;
