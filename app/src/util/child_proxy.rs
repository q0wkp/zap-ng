// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Has the programs that ZapNG runs for a request of its own (`curl`, `git`, `gh`) follow the proxy
//! setting.

use command::r#async::Command;
use http_client::current_proxy_config;
use url::Url;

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
