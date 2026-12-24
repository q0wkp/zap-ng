// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The proxy variables of a new shell on this machine, for the programs that run in it.
//!
//! What the user has set comes first. Where ZapNG's own environment names any proxy, nothing is added:
//! a second proxy beside it could take over a part of the traffic. A list of exceptions that is there
//! is kept as it is. The start-up files of the shell run later, and what they export replaces a
//! variable given here.
//!
//! The names are in lower case alone. `curl` reads `http_proxy` in no other, and the programs that
//! read both cases mostly read the lower one first; with both given, a start-up file that exports
//! one case would leave the other with another value.

use std::ffi::OsString;

use super::{ProxyConfig, Url, for_program, with_this_machine};

impl ProxyConfig {
    /// The variables to add for a shell that inherits those named in `set`.
    ///
    /// Empty for a proxy with credentials: every program of the shell would get them, and the proxy is
    /// of no use without them.
    pub fn shell_env(
        &self,
        set: impl IntoIterator<Item = OsString>,
    ) -> Vec<(&'static str, String)> {
        let set: Vec<_> = set.into_iter().collect();
        let is_set = |name: &str| set.iter().any(|set| set.eq_ignore_ascii_case(name));
        if ["http_proxy", "https_proxy", "all_proxy"]
            .into_iter()
            .any(is_set)
        {
            return Vec::new();
        }

        let custom = self.custom_url();
        let proxies: Vec<_> = match &custom {
            Some(proxy) => ["http_proxy", "https_proxy", "all_proxy"]
                .map(|name| (name, proxy.clone()))
                .into(),
            None => [("http_proxy", "http"), ("https_proxy", "https")]
                .into_iter()
                .filter_map(|(name, scheme)| {
                    let any_host = Url::parse(&format!("{scheme}://host.invalid/")).ok()?;
                    Some((name, self.proxy_for(&any_host)?))
                })
                .collect(),
        };
        if proxies
            .iter()
            .any(|(_, proxy)| !proxy.username().is_empty() || proxy.password().is_some())
        {
            log::info!("the proxy has credentials, so the new shell is not told of it");
            return Vec::new();
        }
        let mut vars: Vec<_> = proxies
            .iter()
            .map(|(name, proxy)| (*name, for_program(proxy)))
            .collect();
        if !vars.is_empty() && !is_set("no_proxy") {
            let exceptions = match custom {
                Some(_) => self.no_proxy.clone(),
                None => system_exceptions().join(","),
            };
            let exceptions: Vec<_> = exceptions.split(',').map(exception_for_programs).collect();
            vars.push(("no_proxy", with_this_machine(&exceptions.join(","))));
        }
        vars
    }
}

/// `*.local` and `169.254/16`, the forms of the macOS settings, as programs know them.
fn exception_for_programs(exception: &str) -> String {
    let exception = exception.trim();
    if let Some(domain) = exception.strip_prefix("*.") {
        return format!(".{domain}");
    }
    if let Some((network, bits)) = exception.split_once('/') {
        let missing = 4_usize.saturating_sub(network.split('.').count());
        if missing > 0 && network.split('.').all(|part| part.parse::<u8>().is_ok()) {
            return format!("{network}{}/{bits}", ".0".repeat(missing));
        }
    }
    exception.to_owned()
}

/// The hosts that the system settings except from the proxy. Those of the environment count as set.
#[cfg(target_os = "macos")]
fn system_exceptions() -> Vec<String> {
    use system_configuration::core_foundation::array::CFArray;
    use system_configuration::core_foundation::base::{CFType, TCFType as _};
    use system_configuration::core_foundation::string::CFString;
    use system_configuration::dynamic_store::SCDynamicStoreBuilder;
    use system_configuration::sys::schema_definitions::kSCPropNetProxiesExceptionsList;

    let Some(proxies) = SCDynamicStoreBuilder::new("zap-ng")
        .build()
        .and_then(|store| store.get_proxies())
    else {
        return Vec::new();
    };
    // SAFETY: the key is a constant of the system's library.
    let key = unsafe { kSCPropNetProxiesExceptionsList };
    let Some(list) = proxies
        .find(key)
        .and_then(|list| list.downcast::<CFArray>())
    else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            // SAFETY: the items of a property list are Core Foundation objects, which the list holds.
            let item = unsafe { CFType::wrap_under_get_rule(*item) };
            Some(item.downcast::<CFString>()?.to_string())
        })
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn system_exceptions() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
#[path = "proxy_shell_env_tests.rs"]
mod tests;
