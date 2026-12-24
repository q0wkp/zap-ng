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
//! - `System` reads `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY`. Where none of them names
//!   a proxy, it takes that of the macOS system settings, with its exceptions unless `NO_PROXY` is set.
//! - `Custom` 显式指定 URL / basic auth / no_proxy 列表。
//! - `Off` 完全禁用代理(含环境变量)。
//!
//! Requests to this machine ([`websocket::is_this_machine`]) go direct in every mode.
//! [`ProxyConfig::proxy_for`] is the one rule for everything that follows the setting.
//!
//! 应用通过 [`set_global_proxy_config`] 在启动 / 设置变更时注入配置。
//!
//! A client keeps the setting it was made under for as long as it lives, and so do its connections: an
//! open one is never used under another setting, where it could carry a new proxy's credentials to a
//! server. What outlives a change of the setting holds a [`FollowingClient`], which gives the client
//! for each request and makes a new one after a change. Requests under way finish on the old one.

use std::ffi::OsString;
use std::fmt;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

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
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProxyConfig {
    pub mode: ProxyMode,
    /// 例:`http://proxy.corp:8080`。仅在 [`ProxyMode::Custom`] 下生效。
    pub url: String,
    pub username: String,
    pub password: String,
    /// 逗号分隔的 host 列表;空字符串表示无例外。
    pub no_proxy: String,
}

/// Leaves out the credentials, and the URL, which can hold them too.
impl fmt::Debug for ProxyConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProxyConfig")
            .field("mode", &self.mode)
            .field("no_proxy", &self.no_proxy)
            .finish_non_exhaustive()
    }
}

impl ProxyConfig {
    /// The proxy for a request to `url`, or `None` when it goes direct.
    ///
    /// A `Custom` configuration without a valid URL follows the system.
    pub fn proxy_for(&self, url: &Url) -> Option<Url> {
        if websocket::is_this_machine(url.host_str()?) {
            return None;
        }
        let uri = url.as_str().parse().ok()?;
        let intercept = if self.mode == ProxyMode::Off {
            None
        } else if let Some(custom) = self.custom_matcher() {
            custom.intercept(&uri)
        } else if environment_names_a_proxy() {
            Matcher::from_env().intercept(&uri)
        } else {
            let system = SystemProxy::current();
            let own = environment_no_proxy();
            if own.is_none() && system.excepts_beyond_list(url.host_str()?) {
                return None;
            }
            let no_proxy = own.unwrap_or_else(|| system.no_proxy());
            system.matcher(&no_proxy).intercept(&uri)
        };
        proxy_url(&intercept?)
    }

    /// This setting for a client of its own kind.
    pub fn proxy(self) -> reqwest::Proxy {
        reqwest::Proxy::custom(move |url| self.proxy_for(url))
    }

    /// A builder for a client that keeps this setting.
    #[allow(
        clippy::disallowed_methods,
        reason = "the rule itself: every client starts here"
    )]
    pub fn client_builder(self) -> reqwest::ClientBuilder {
        reqwest::Client::builder().proxy(self.proxy())
    }

    /// The proxy variables for a program that makes connections of its own (`curl`, `git`): the value
    /// of each that is to be set, or `None` where it is to be removed. The credentials go this way
    /// because every user of the machine can read a program's arguments.
    ///
    /// In `System` the program is told the proxy for `destination`; where that is not known, it finds
    /// the proxies of the environment there itself, and is told those of the system settings.
    pub fn child_env(&self, destination: Option<&Url>) -> Vec<(&'static str, Option<String>)> {
        const PROXY: [&str; 6] = [
            "http_proxy",
            "HTTP_PROXY",
            "https_proxy",
            "HTTPS_PROXY",
            "all_proxy",
            "ALL_PROXY",
        ];
        const NO_PROXY: [&str; 2] = ["no_proxy", "NO_PROXY"];
        let all = |names: &[&'static str], value: Option<String>| {
            names
                .iter()
                .map(|name| (*name, value.clone()))
                .collect::<Vec<_>>()
        };

        if self.mode == ProxyMode::Off {
            return [all(&PROXY, None), all(&NO_PROXY, None)].concat();
        }
        if let Some(proxy) = self.custom_url() {
            let no_proxy = with_this_machine(&as_programs_know(&self.no_proxy));
            let proxy = for_program(&proxy);
            return [all(&NO_PROXY, Some(no_proxy)), all(&PROXY, Some(proxy))].concat();
        }
        let mut vars = all(&NO_PROXY, Some(with_this_machine(&system_no_proxy())));
        match destination {
            Some(url) => {
                if let Some(proxy) = self.proxy_for(url) {
                    vars.extend(all(&PROXY, Some(for_program(&proxy))));
                }
            }
            None if environment_names_a_proxy() => {}
            None => {
                let [http, https] = system_proxies().map(|proxy| proxy.as_ref().map(for_program));
                vars.extend(
                    http.into_iter()
                        .flat_map(|proxy| all(&PROXY[..2], Some(proxy))),
                );
                vars.extend(
                    https
                        .into_iter()
                        .flat_map(|proxy| all(&PROXY[2..4], Some(proxy))),
                );
            }
        }
        vars
    }

    /// The proxy of the settings with its credentials, where the mode is `Custom` and it is valid.
    fn custom_url(&self) -> Option<Url> {
        if self.mode != ProxyMode::Custom {
            return None;
        }
        let mut url = parse_proxy_url(self.url.trim())?;
        if !self.username.is_empty() || !self.password.is_empty() {
            set_credentials(&mut url, &self.username, &self.password);
        }
        Some(url)
    }

    fn custom_matcher(&self) -> Option<Matcher> {
        Some(
            Matcher::builder()
                .all(self.custom_url()?.as_str())
                .no(as_programs_know(&self.no_proxy))
                .build(),
        )
    }
}

fn environment_variable(name: &str) -> Option<OsString> {
    std::env::var_os(name).or_else(|| std::env::var_os(name.to_ascii_lowercase()))
}

/// Whether the environment settles which proxy there is, for whatever scheme. The programs of a
/// terminal see nothing but the environment then, so ZapNG adds nothing of the system settings to it.
fn environment_names_a_proxy() -> bool {
    ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"]
        .into_iter()
        .any(|name| environment_variable(name).is_some())
}

fn environment_no_proxy() -> Option<String> {
    environment_variable("NO_PROXY").map(|list| list.to_string_lossy().into_owned())
}

/// The exceptions that hold in `System`.
fn system_no_proxy() -> String {
    match environment_no_proxy() {
        Some(no_proxy) => no_proxy,
        None if environment_names_a_proxy() => String::new(),
        None => SystemProxy::current().no_proxy(),
    }
}

/// The list `no_proxy` of the settings, where the forms of the macOS settings are understood too.
fn as_programs_know(no_proxy: &str) -> String {
    let exceptions = no_proxy.split(',').map(exception_for_programs);
    exceptions.collect::<Vec<_>>().join(",")
}

/// The proxies of the system settings, for HTTP and for HTTPS.
fn system_proxies() -> [Option<Url>; 2] {
    let SystemProxy { http, https, .. } = SystemProxy::current();
    [http, https].map(|proxy| parse_proxy_url(&proxy?))
}

/// `proxy` as the value of a variable, always with its port: `curl` takes 1080 for one that is left out,
/// and `Url` leaves out the usual port of a scheme.
fn for_program(proxy: &Url) -> String {
    let credentials = match proxy.password() {
        Some(password) => format!("{}:{password}@", proxy.username()),
        None if proxy.username().is_empty() => String::new(),
        None => format!("{}@", proxy.username()),
    };
    format!(
        "{}://{credentials}{}:{}",
        proxy.scheme(),
        proxy.host_str().unwrap_or_default(),
        proxy.port_or_known_default().unwrap_or(1080),
    )
}

/// The list of exceptions `no_proxy` for a program, with this machine on it.
fn with_this_machine(no_proxy: &str) -> String {
    let hosts = no_proxy
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty());
    // `curl` takes a `*` only where it stands alone.
    if hosts.clone().any(|host| host == "*") {
        return "*".to_owned();
    }
    ["localhost", "127.0.0.1", "::1"]
        .into_iter()
        .chain(hosts)
        .collect::<Vec<_>>()
        .join(",")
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
/// Every client made from now on has it, and every [`FollowingClient`] from its next request.
pub fn set_global_proxy_config(cfg: ProxyConfig) {
    if cfg.mode == ProxyMode::Custom && cfg.custom_url().is_none() {
        log::warn!("HTTP 代理设置为 Custom 但 URL 为空或无效,退回系统代理");
    }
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

/// A builder for a client with the setting as it stands, for one that does not outlive its task.
/// What lives longer holds a [`FollowingClient`].
pub fn client_builder() -> reqwest::ClientBuilder {
    current_proxy_config().client_builder()
}

type Build = dyn Fn(ProxyConfig) -> reqwest::ClientBuilder + Send + Sync;

/// A client that follows the setting for as long as it lives. Its clones share one client.
#[derive(Clone)]
pub struct FollowingClient {
    build: Arc<Build>,
    made: Arc<Mutex<(ProxyConfig, reqwest::Client)>>,
}

impl FollowingClient {
    /// `build` makes the client for a setting, and keeps to it: with [`ProxyConfig::client_builder`],
    /// or with a proxy that asks [`ProxyConfig::proxy_for`].
    pub fn new(
        build: impl Fn(ProxyConfig) -> reqwest::ClientBuilder + Send + Sync + 'static,
    ) -> reqwest::Result<Self> {
        let config = current_proxy_config();
        let client = build(config.clone()).build()?;
        Ok(Self {
            build: Arc::new(build),
            made: Arc::new(Mutex::new((config, client))),
        })
    }

    /// The client for a request that is sent now. It is not kept for later ones.
    pub fn current(&self) -> reqwest::Client {
        let config = current_proxy_config();
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if made.0 != config {
            match (self.build)(config.clone()).build() {
                // The connections that the old client keeps open for later requests close with it.
                Ok(client) => *made = (config, client),
                Err(error) => log::error!("no client for the new proxy setting: {error}"),
            }
        }
        made.1.clone()
    }
}

impl std::fmt::Debug for FollowingClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FollowingClient").finish_non_exhaustive()
    }
}

/// The name of the proxy that a client connects to, for a client whose own DNS resolver refuses
/// internal addresses: the proxy may have one, a target may not.
#[derive(Clone, Default)]
pub struct ProxyHost(Arc<RwLock<Option<String>>>);

impl ProxyHost {
    /// [`ProxyConfig::proxy`], which also notes the proxy's name for each connection.
    pub fn proxy(&self, config: ProxyConfig) -> reqwest::Proxy {
        let noted = self.clone();
        reqwest::Proxy::custom(move |url| {
            let proxy = config.proxy_for(url);
            noted.note(url, proxy.as_ref());
            proxy
        })
    }

    /// A target with the proxy's own name is held to the rules for targets.
    fn note(&self, target: &Url, proxy: Option<&Url>) {
        let name = proxy
            .and_then(Url::host_str)
            .filter(|name| target.host_str() != Some(name))
            .map(str::to_owned);
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = name;
    }

    /// Whether `name` is looked up in order to reach the proxy, not a target.
    pub fn is(&self, name: &str) -> bool {
        let noted = self.0.read().unwrap_or_else(PoisonError::into_inner);
        noted
            .as_deref()
            .is_some_and(|proxy| proxy.eq_ignore_ascii_case(name))
    }
}

#[path = "proxy_shell_env.rs"]
mod shell_env;
#[path = "proxy_system.rs"]
mod system;
pub use system::SystemProxy;
use system::exception_for_programs;

#[cfg(any(test, feature = "test-util"))]
#[path = "proxy_test_util.rs"]
pub mod test_util;

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
