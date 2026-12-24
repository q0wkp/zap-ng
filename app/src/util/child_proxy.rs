// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Has the programs that ZapNG runs for a request of its own (`curl`, `git`, `gh`) follow the proxy
//! setting, and tells the shells of its terminals.

#[cfg(feature = "local_tty")]
use std::collections::HashMap;
#[cfg(feature = "local_tty")]
use std::ffi::OsString;

use command::r#async::Command;
use http_client::current_proxy_config;
use url::Url;
#[cfg(feature = "local_tty")]
use warp_terminal::local_tty::shell::ShellStarter;

/// Gives `command` the proxy of the setting. `destination` is where it connects to, if that is known.
pub(crate) fn follow_proxy_setting(command: &mut Command, destination: Option<&str>) {
    let destination = destination.and_then(|url| Url::parse(url).ok());
    for (name, value) in current_proxy_config().child_env(destination.as_ref()) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

/// Adds the proxy of the setting to `env_vars`, the variables of a new terminal whose shell inherits
/// the environment of ZapNG as well, the credentials of the proxy included. A container gets nothing.
#[cfg(feature = "local_tty")]
pub(crate) fn tell_shell_of_proxy(
    shell: &ShellStarter,
    env_vars: &mut HashMap<OsString, OsString>,
) {
    if shell.is_docker_sandbox() {
        return;
    }
    let set = std::env::vars_os().map(|(name, _)| name);
    let set: Vec<_> = set.chain(env_vars.keys().cloned()).collect();
    for (name, value) in current_proxy_config().shell_env(set) {
        env_vars.insert(name.into(), value.into());
    }
}

#[cfg(all(test, feature = "local_tty"))]
#[path = "child_proxy_tests.rs"]
mod tests;
