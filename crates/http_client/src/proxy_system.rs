// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The proxy of the macOS system settings and the hosts excepted from it, for all that follow it:
//! ZapNG's own requests, the programs it runs and the shells of its terminals.

use hyper_util::client::proxy::matcher::Matcher;

/// What the system settings say. Empty on other systems.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemProxy {
    /// `host:port`, as [`Self::https`].
    pub http: Option<String>,
    pub https: Option<String>,
    /// As they stand there: `*.local`, `169.254/16`, `example.com`.
    pub exceptions: Vec<String>,
    /// Whether names without a dot go direct.
    pub exclude_simple_hostnames: bool,
}

impl SystemProxy {
    /// The settings as they stand, or in tests those that the test gives, never the machine's.
    pub(super) fn current() -> Self {
        #[cfg(any(test, feature = "test-util"))]
        return super::test_util::system_proxy();
        #[cfg(not(any(test, feature = "test-util")))]
        Self::read()
    }

    pub(super) fn matcher(&self, no_proxy: &str) -> Matcher {
        Matcher::builder()
            .http(self.http.as_deref().unwrap_or_default())
            .https(self.https.as_deref().unwrap_or_default())
            .no(no_proxy)
            .build()
    }

    /// The exceptions as a `no_proxy` list. A name covers the names below it there, so it does for
    /// ZapNG's own requests too, which go by this list.
    pub(super) fn no_proxy(&self) -> String {
        let exceptions = self.exceptions.iter();
        exceptions
            .map(|exception| exception_for_programs(exception))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Whether `host` goes direct by an exception that a `no_proxy` list has no form for.
    pub(super) fn excepts_beyond_list(&self, host: &str) -> bool {
        let is_simple = !host.contains(['.', ':']);
        self.exclude_simple_hostnames && is_simple
            || self
                .exceptions
                .iter()
                .map(|exception| exception.trim())
                .filter(|exception| exception.contains('*'))
                .any(|exception| matches_wildcards(exception, host))
    }
}

/// Whether `pattern`, in which each `*` stands for any text, is the whole of `host`.
fn matches_wildcards(pattern: &str, host: &str) -> bool {
    let (pattern, host) = (pattern.to_ascii_lowercase(), host.to_ascii_lowercase());
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == host;
    };
    let Some(mut host) = host.strip_prefix(start) else {
        return false;
    };
    let (middle, end) = rest.rsplit_once('*').unwrap_or(("", rest));
    for part in middle.split('*') {
        let Some(at) = host.find(part) else {
            return false;
        };
        host = &host[at + part.len()..];
    }
    host.ends_with(end)
}

/// `*.local`, `169.254/16`, `10.1` and `10.*`, the forms of the macOS settings, as programs know them.
pub(super) fn exception_for_programs(exception: &str) -> String {
    let exception = exception.trim();
    if exception.len() > 1
        && let Some(domain) = exception.strip_prefix('*')
    {
        return domain.to_owned();
    }
    let (network, bits) = match exception.split_once('/') {
        Some((network, bits)) => (network, Some(bits)),
        None => (exception.trim_end_matches(".*"), None),
    };
    let parts: Vec<_> = network.split('.').collect();
    if parts.len() < 4 && parts.iter().all(|part| part.parse::<u8>().is_ok()) {
        let bits = bits.map_or_else(|| (8 * parts.len()).to_string(), str::to_owned);
        return format!("{network}{}/{bits}", ".0".repeat(4 - parts.len()));
    }
    exception.to_owned()
}

#[cfg(not(target_os = "macos"))]
impl SystemProxy {
    pub fn read() -> Self {
        Self::default()
    }
}

#[cfg(target_os = "macos")]
impl SystemProxy {
    /// Reads the settings as they stand. A SOCKS proxy and an automatic configuration are not among
    /// what is read.
    pub fn read() -> Self {
        use system_configuration::core_foundation::array::CFArray;
        use system_configuration::core_foundation::base::{CFType, TCFType as _};
        use system_configuration::core_foundation::number::CFNumber;
        use system_configuration::core_foundation::string::{CFString, CFStringRef};
        use system_configuration::dynamic_store::SCDynamicStoreBuilder;
        use system_configuration::sys::schema_definitions::{
            kSCPropNetProxiesExceptionsList, kSCPropNetProxiesExcludeSimpleHostnames,
            kSCPropNetProxiesHTTPEnable, kSCPropNetProxiesHTTPPort, kSCPropNetProxiesHTTPProxy,
            kSCPropNetProxiesHTTPSEnable, kSCPropNetProxiesHTTPSPort, kSCPropNetProxiesHTTPSProxy,
        };

        let Some(settings) = SCDynamicStoreBuilder::new("zap-ng")
            .build()
            .and_then(|store| store.get_proxies())
        else {
            return Self::default();
        };
        let number = |key: CFStringRef| settings.find(key)?.downcast::<CFNumber>()?.to_i32();
        let text = |key: CFStringRef| Some(settings.find(key)?.downcast::<CFString>()?.to_string());
        let proxy = |enabled, host, port| {
            if number(enabled) != Some(1) {
                return None;
            }
            let host = text(host).filter(|host| !host.is_empty())?;
            Some(match number(port) {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        };
        // SAFETY: the keys are constants of the system's library.
        unsafe {
            Self {
                http: proxy(
                    kSCPropNetProxiesHTTPEnable,
                    kSCPropNetProxiesHTTPProxy,
                    kSCPropNetProxiesHTTPPort,
                ),
                https: proxy(
                    kSCPropNetProxiesHTTPSEnable,
                    kSCPropNetProxiesHTTPSProxy,
                    kSCPropNetProxiesHTTPSPort,
                ),
                exceptions: settings
                    .find(kSCPropNetProxiesExceptionsList)
                    .and_then(|list| list.downcast::<CFArray>())
                    .map(|list| {
                        let items = list.iter();
                        // The items of a property list are objects, which the list holds.
                        let items = items.map(|item| CFType::wrap_under_get_rule(*item));
                        items
                            .filter_map(|item| Some(item.downcast::<CFString>()?.to_string()))
                            .collect()
                    })
                    .unwrap_or_default(),
                exclude_simple_hostnames: number(kSCPropNetProxiesExcludeSimpleHostnames)
                    == Some(1),
            }
        }
    }
}

#[cfg(test)]
#[path = "proxy_system_tests.rs"]
mod tests;
