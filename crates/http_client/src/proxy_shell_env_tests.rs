// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::super::test_util::{ProxySetting, REMOTE_URL, TestServer};
use super::super::{SystemProxy, current_proxy_config};
use super::*;

const THIS_MACHINE: &str = "localhost,127.0.0.1,::1";

fn custom(url: &str) -> ProxyConfig {
    ProxyConfig {
        mode: ProxyMode::Custom,
        url: url.to_owned(),
        ..Default::default()
    }
}

fn shell_env(config: &ProxyConfig, set: &[&str]) -> Vec<(&'static str, String)> {
    config.shell_env(set.iter().map(OsString::from))
}

fn owned(vars: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    vars.iter()
        .map(|(name, value)| (*name, (*value).to_owned()))
        .collect()
}

#[test]
fn custom_mode_gives_the_proxy_of_the_settings() {
    for (url, value) in [
        ("proxy.corp:8080", "http://proxy.corp:8080"),
        ("https://proxy.corp", "https://proxy.corp:443"),
        ("socks5h://proxy.corp:1080", "socks5h://proxy.corp:1080"),
    ] {
        assert_eq!(
            shell_env(&custom(url), &["PATH"]),
            owned(&[
                ("http_proxy", value),
                ("https_proxy", value),
                ("all_proxy", value),
                ("no_proxy", THIS_MACHINE),
            ])
        );
    }
}

#[test]
fn system_mode_gives_what_the_rule_finds_for_each_scheme() {
    let setting = ProxySetting::hold();
    let system = ProxyConfig {
        mode: ProxyMode::System,
        ..Default::default()
    };
    setting.set_system(SystemProxy {
        https: Some("system.corp:3128".to_owned()),
        ..Default::default()
    });
    assert_eq!(
        shell_env(&system, &[]),
        owned(&[
            ("https_proxy", "http://system.corp:3128"),
            ("no_proxy", THIS_MACHINE),
        ])
    );
    // One that comes from the environment is inherited as it is.
    assert!(shell_env(&system, &["HTTPS_PROXY"]).is_empty());
}

#[test]
fn off_adds_nothing() {
    let setting = ProxySetting::hold();
    setting.set_system(SystemProxy {
        https: Some("system.corp:3128".to_owned()),
        ..Default::default()
    });
    let off = ProxyConfig {
        mode: ProxyMode::Off,
        ..custom("proxy.corp:8080")
    };
    assert!(shell_env(&off, &[]).is_empty());
}

#[test]
fn a_proxy_that_the_user_has_set_stays_the_only_one() {
    let custom = custom("proxy.corp:8080");
    for name in ["http_proxy", "HTTP_PROXY", "HTTPS_PROXY", "all_proxy"] {
        assert!(shell_env(&custom, &[name]).is_empty(), "{name}");
    }
}

#[test]
fn exceptions_that_the_user_has_set_stay() {
    for name in ["no_proxy", "NO_PROXY"] {
        let env = shell_env(&custom("proxy.corp:8080"), &[name]);
        assert_eq!(env.len(), 3);
        assert!(env.iter().all(|(name, _)| *name != "no_proxy"), "{env:?}");
    }
}

#[test]
fn exceptions_are_written_as_programs_know_them() {
    for (no_proxy, value) in [
        ("*.local, 169.254/16", ".local,169.254.0.0/16"),
        ("10/8,192.168.0.0/16", "10.0.0.0/8,192.168.0.0/16"),
        ("fe80::/10, .internal ,", "fe80::/10,.internal"),
    ] {
        let env = shell_env(
            &ProxyConfig {
                no_proxy: no_proxy.to_owned(),
                ..custom("proxy.corp:8080")
            },
            &[],
        );
        let value = format!("{THIS_MACHINE},{value}");
        assert!(env.contains(&("no_proxy", value)), "{env:?}");
    }
    // ZapNG reads the list of the settings in the same way.
    let config = ProxyConfig {
        no_proxy: "*.local, 169.254/16".to_owned(),
        ..custom("proxy.corp:8080")
    };
    for (url, direct) in [
        ("http://printer.local/", true),
        ("http://169.254.1.1/", true),
        ("http://example.com/", false),
    ] {
        assert_eq!(config.proxy_for(&url.parse().unwrap()).is_none(), direct);
    }
}

#[test]
fn credentials_never_reach_a_shell() {
    let settings = |username: &str, password: &str| ProxyConfig {
        username: username.to_owned(),
        password: password.to_owned(),
        ..custom("proxy.corp:8080")
    };
    for config in [
        settings("user", "secret"),
        settings("user", ""),
        settings("", "secret"),
        custom("http://user:secret@proxy.corp:8080"),
    ] {
        assert!(shell_env(&config, &[]).is_empty());
    }
}

#[test]
fn curl_in_a_shell_uses_the_proxy_and_reaches_this_machine() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    if !std::env::split_paths(&path).any(|dir| dir.join("curl").is_file()) {
        eprintln!("skipped: curl is not installed");
        return;
    }
    let setting = ProxySetting::hold();
    let (proxy, local) = (TestServer::start(), TestServer::start());
    setting.set_custom(proxy.address().to_string());
    for url in [REMOTE_URL, local.url().as_str()] {
        let status = command::blocking::Command::new("curl")
            .args(["-q", "-sS", "--max-time", "20", url])
            .envs(current_proxy_config().shell_env([]))
            .stdin(command::Stdio::null())
            .stdout(command::Stdio::null())
            .status()
            .expect("curl runs");
        assert!(status.success());
    }
    assert_eq!((proxy.take().len(), local.take().len()), (1, 1));
}
