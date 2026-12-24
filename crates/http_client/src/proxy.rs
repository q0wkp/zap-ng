// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: removed the Windows-only code paths; renamed the Warp and Zap names to ZapNG.

//! 全局 HTTP 代理配置。
//!
//! 见 Issue #72:ZapNG 需要一个全局可配置的代理设置,统一覆盖所有出站 HTTP
//! 请求(BYOP 拉模型列表、autoupdate、对话加载等)。
//!
//! 设计要点:
//! - 三档 [`ProxyMode`]:`System` / `Custom` / `Off`。
//! - `System` reads `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY`, and on macOS the
//!   system settings for what the variables leave unset.
//! - `Custom` 显式指定 URL / basic auth / no_proxy 列表。
//! - `Off` 调用 [`reqwest::ClientBuilder::no_proxy`],完全禁用代理(含环境变量)。
//!
//! Requests to this machine ([`websocket::is_this_machine`]) go direct in every mode.
//! [`ProxyConfig::reqwest_proxy`] is the one rule for all reqwest clients that follow the setting.
//!
//! 应用通过 [`set_global_proxy_config`] 在启动 / 设置变更时注入配置,
//! 后续所有 [`crate::Client::new`] 调用会读取该全局值并应用到 reqwest。
//!
//! reqwest 不支持已构造 `Client` 的运行时代理切换,因此调用方在变更设置后必须
//! 重建 Client 实例(例如 `AutoupdateState::new(http_client::Client::new())`)。

use std::sync::{OnceLock, RwLock};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use hyper_util::client::proxy::matcher::{Intercept, Matcher};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::Url;

/// 全局代理模式。
///
/// `Off` holds until the app has read the settings, whose own default is `System`: a client made
/// before that, or in a unit test, uses no proxy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProxyMode {
    /// 禁用代理,包括环境变量。
    #[default]
    Off,
    /// 跟随系统 / 环境变量。
    System,
    /// 使用 [`ProxyConfig::url`] 中显式配置的代理。
    Custom,
}

impl ProxyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            ProxyMode::System => "system",
            ProxyMode::Custom => "custom",
            ProxyMode::Off => "off",
        }
    }

    pub fn from_str_lenient(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "system" => ProxyMode::System,
            "custom" => ProxyMode::Custom,
            // off / disabled / none / 未知 都退回 Off,避免意外走系统代理。
            _ => ProxyMode::Off,
        }
    }
}

/// 已解析的全局代理配置。
///
/// `username` 在 settings.toml 中明文存储,`password` 通过 `managed_secrets`
/// 单独保存(与 BYOP API key 同模式),由调用方在装配本结构前注入到 [`Self::password`]。
#[derive(Clone, Debug, Default)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    /// 例:`http://proxy.corp:8080`。仅在 [`ProxyMode::Custom`] 下生效。
    pub url: String,
    pub username: String,
    pub password: String,
    /// 逗号分隔的 host 列表;空字符串表示无例外。
    pub no_proxy: String,
}

impl ProxyConfig {
    /// 将本配置应用到 `reqwest::ClientBuilder`。
    pub fn apply(&self, builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
        match self.reqwest_proxy() {
            Some(proxy) => builder.proxy(proxy),
            None => builder.no_proxy(),
        }
    }

    /// The proxy rule of this configuration, or `None` when no proxy is to be used at all.
    ///
    /// A `Custom` configuration without a valid URL follows the system, with a warning in the log.
    pub fn reqwest_proxy(&self) -> Option<reqwest::Proxy> {
        let matcher = self.matcher()?;
        Some(reqwest::Proxy::custom(move |url| proxy_for(&matcher, url)))
    }

    fn matcher(&self) -> Option<Matcher> {
        match self.mode {
            ProxyMode::Off => None,
            ProxyMode::System => Some(Matcher::from_system()),
            ProxyMode::Custom => Some(self.custom_matcher().unwrap_or_else(Matcher::from_system)),
        }
    }

    fn custom_matcher(&self) -> Option<Matcher> {
        let trimmed = self.url.trim();
        if trimmed.is_empty() {
            log::warn!("HTTP 代理设置为 Custom 但 URL 为空,退回系统代理");
            return None;
        }
        let Some(mut url) = parse_proxy_url(trimmed) else {
            log::warn!("HTTP 代理 URL '{trimmed}' 无效,退回系统代理");
            return None;
        };
        if !self.username.is_empty() || !self.password.is_empty() {
            set_credentials(&mut url, &self.username, &self.password);
        }
        Some(
            Matcher::builder()
                .all(url.as_str())
                .no(self.no_proxy.trim())
                .build(),
        )
    }
}

/// The proxy for a request to `url`, or `None` when it goes direct.
fn proxy_for(matcher: &Matcher, url: &Url) -> Option<Url> {
    if websocket::is_this_machine(url.host_str()?) {
        return None;
    }
    let intercept = matcher.intercept(&url.as_str().parse().ok()?)?;
    proxy_url(&intercept)
}

/// The URL of a matched proxy, with the credentials that the matcher keeps apart from it.
fn proxy_url(intercept: &Intercept) -> Option<Url> {
    let mut url = Url::parse(&intercept.uri().to_string()).ok()?;
    if let Some((username, password)) = intercept.raw_auth() {
        set_credentials(&mut url, username, password);
    } else if let Some(header) = intercept.basic_auth() {
        let encoded = header.to_str().ok()?.strip_prefix("Basic ")?;
        let userinfo = String::from_utf8(BASE64.decode(encoded).ok()?).ok()?;
        let (username, password) = userinfo.split_once(':')?;
        set_credentials(&mut url, username, password);
    }
    Some(url)
}

/// Encodes the credentials itself, since `Url` leaves a `%` in them as it is.
fn set_credentials(url: &mut Url, username: &str, password: &str) {
    let encode = |text| utf8_percent_encode(text, NON_ALPHANUMERIC).to_string();
    // Fails only for a URL without a host, which is no proxy's.
    let _ = url.set_username(&encode(username));
    let _ = url.set_password(Some(&encode(password)));
}

/// Parses a proxy URL, taking one without a scheme (`proxy.corp:8080`) for an HTTP proxy.
fn parse_proxy_url(raw: &str) -> Option<Url> {
    let url = if raw.contains("://") {
        Url::parse(raw)
    } else {
        Url::parse(&format!("http://{raw}"))
    };
    url.ok().filter(Url::has_host)
}

static GLOBAL_PROXY_CONFIG: OnceLock<RwLock<ProxyConfig>> = OnceLock::new();

fn slot() -> &'static RwLock<ProxyConfig> {
    GLOBAL_PROXY_CONFIG.get_or_init(|| RwLock::new(ProxyConfig::default()))
}

/// 安装新的全局代理配置。
///
/// 仅影响该调用之后构造的 `Client`。`reqwest::Client` 一旦构造完成无法切换
/// 代理,因此应用层在变更设置后需要重建所有共享的 Client 实例。
pub fn set_global_proxy_config(cfg: ProxyConfig) {
    let lock = slot();
    if let Ok(mut guard) = lock.write() {
        *guard = cfg;
    } else {
        log::error!("写入全局 HTTP 代理配置失败:RwLock 已 poison");
    }
}

/// 读取当前的全局代理配置(若未设置则返回默认值)。
pub fn current_proxy_config() -> ProxyConfig {
    let lock = slot();
    match lock.read() {
        Ok(guard) => guard.clone(),
        Err(err) => {
            log::error!("读取全局 HTTP 代理配置失败:RwLock 已 poison({err})");
            ProxyConfig::default()
        }
    }
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
