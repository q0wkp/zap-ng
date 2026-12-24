// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The proxy variables of a new shell on this machine, for the programs that run in it.
//!
//! What the user has set comes first. Where ZapNG's own environment names any proxy, nothing is added:
//! a second proxy beside it could take over a part of the traffic. A list of exceptions that is there
//! is kept as it is. The start-up files of the shell run later, and what they export replaces a
//! variable given here.
//!
//! The credentials of the proxy are part of the variables, percent-encoded, so every program of the
//! shell can read them. The settings page says so where they are entered.
//!
//! The names are in lower case alone. `curl` reads `http_proxy` in no other, and the programs that
//! read both cases mostly read the lower one first; with both given, a start-up file that exports
//! one case would leave the other with another value.

use std::ffi::OsString;

use super::{
    ProxyConfig, ProxyMode, as_programs_know, for_program, system_no_proxy, system_proxies,
    with_this_machine,
};

impl ProxyConfig {
    /// The variables to add for a shell that inherits those named in `set`. The values can hold the
    /// credentials of the proxy, so they are not to be logged.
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
            None if self.mode == ProxyMode::Off => Vec::new(),
            None => ["http_proxy", "https_proxy"]
                .into_iter()
                .zip(system_proxies())
                .filter_map(|(name, proxy)| Some((name, proxy?)))
                .collect(),
        };
        let mut vars: Vec<_> = proxies
            .iter()
            .map(|(name, proxy)| (*name, for_program(proxy)))
            .collect();
        if !vars.is_empty() && !is_set("no_proxy") {
            let exceptions = match custom {
                Some(_) => as_programs_know(&self.no_proxy),
                None => system_no_proxy(),
            };
            vars.push(("no_proxy", with_this_machine(&exceptions)));
        }
        vars
    }
}

#[cfg(test)]
#[path = "proxy_shell_env_tests.rs"]
mod tests;
