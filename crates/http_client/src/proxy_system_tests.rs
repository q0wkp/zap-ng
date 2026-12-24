// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use reqwest::Url;

use super::super::test_util::ProxySetting;
use super::super::{ProxyConfig, ProxyMode};
use super::*;

const HTTP: &str = "http://web.corp:3128";
const HTTPS: &str = "http://secure.corp:3129";

fn system() -> ProxyConfig {
    ProxyConfig {
        mode: ProxyMode::System,
        ..Default::default()
    }
}

fn settings(exceptions: &[&str]) -> SystemProxy {
    SystemProxy {
        http: Some("web.corp:3128".to_owned()),
        https: Some("secure.corp:3129".to_owned()),
        exceptions: exceptions.iter().map(|&host| host.to_owned()).collect(),
        exclude_simple_hostnames: false,
    }
}

fn goes_direct(host: &str) -> bool {
    let url = Url::parse(&format!("https://{host}/")).unwrap();
    system().proxy_for(&url).is_none()
}

fn shell_env() -> Vec<(&'static str, String)> {
    system().shell_env([])
}

/// The variables of a program that ZapNG runs, in one case, without those to be removed.
fn child_env() -> Vec<(&'static str, String)> {
    let vars = system().child_env(None);
    let vars = vars
        .into_iter()
        .filter(|(name, _)| name.starts_with(char::is_lowercase));
    vars.filter_map(|(name, value)| Some((name, value?)))
        .collect()
}

#[test]
fn each_form_of_an_exception_covers_its_hosts() {
    let setting = ProxySetting::hold();
    for (exception, direct, proxied) in [
        (
            "*.local",
            &["printer.local", "a.b.LOCAL"][..],
            &["local.corp", "x.locale"][..],
        ),
        (
            "*corp.com",
            &["corp.com", "a.corp.com", "mycorp.com"],
            &["corp.com.cn"],
        ),
        ("corp.com", &["corp.com", "a.corp.com"], &["mycorp.com"]),
        (
            "build-*.corp",
            &["build-7.corp"],
            &["build.corp", "build-7.corp.com"],
        ),
        (
            "169.254/16",
            &["169.254.1.2"],
            &["169.253.1.2", "169.254.example"],
        ),
        ("10.0.0.0/8", &["10.200.0.1"], &["11.0.0.1"]),
        ("10.1", &["10.1.2.3"], &["10.2.2.3"]),
        ("172.16.*", &["172.16.9.9"], &["172.17.9.9"]),
        ("192.168.1.7", &["192.168.1.7"], &["192.168.1.70"]),
        ("fd00::/8", &["[fd00::1]"], &["[2001:db8::1]"]),
        ("*", &["example.com", "10.0.0.1", "intranet"], &[]),
        (" , ", &[], &["example.com", "intranet"]),
    ] {
        setting.set_system(settings(&[exception]));
        for host in direct {
            assert!(goes_direct(host), "{exception}: {host}");
        }
        for host in proxied {
            assert!(!goes_direct(host), "{exception}: {host}");
        }
    }
}

/// The list of a Mac where nobody has changed it.
#[test]
fn the_default_exceptions_of_macos_go_direct_everywhere() {
    let setting = ProxySetting::hold();
    setting.set_system(settings(&["*.local", "169.254/16"]));
    assert!(goes_direct("printer.local") && goes_direct("169.254.10.20"));
    assert!(!goes_direct("example.com") && !goes_direct("192.168.1.2"));

    let list = "localhost,127.0.0.1,::1,.local,169.254.0.0/16".to_owned();
    assert!(shell_env().contains(&("no_proxy", list.clone())));
    assert!(child_env().contains(&("no_proxy", list)));
}

#[test]
fn simple_hostnames_go_direct_where_the_settings_exclude_them() {
    let setting = ProxySetting::hold();
    setting.set_system(settings(&[]));
    assert!(!goes_direct("intranet"));

    setting.set_system(SystemProxy {
        exclude_simple_hostnames: true,
        ..settings(&[])
    });
    assert!(goes_direct("intranet"));
    assert!(!goes_direct("intranet.corp") && !goes_direct("[2001:db8::1]"));
}

#[test]
fn requests_programs_and_shells_get_the_same_proxies_and_exceptions() {
    let setting = ProxySetting::hold();
    setting.set_system(settings(&["*.local", "169.254/16", "corp.com"]));

    let proxy_for = |url: &str| system().proxy_for(&Url::parse(url).unwrap()).unwrap();
    assert_eq!(
        proxy_for("http://example.com/").as_str(),
        format!("{HTTP}/")
    );
    assert_eq!(
        proxy_for("https://example.com/").as_str(),
        format!("{HTTPS}/")
    );

    let no_proxy = "localhost,127.0.0.1,::1,.local,169.254.0.0/16,corp.com";
    let expected = [
        ("http_proxy", HTTP),
        ("https_proxy", HTTPS),
        ("no_proxy", no_proxy),
    ]
    .map(|(name, value)| (name, value.to_owned()));
    assert_eq!(shell_env(), expected);
    let mut child = child_env();
    child.sort();
    assert_eq!(child, expected);
    // Of a program's list and of ZapNG itself, the same hosts are excepted.
    let by_list = settings(&[]).matcher(no_proxy);
    for host in ["a.local", "169.254.0.9", "www.corp.com", "example.com"] {
        let direct = by_list.intercept(&format!("https://{host}/").parse().unwrap());
        assert_eq!(goes_direct(host), direct.is_none(), "{host}");
    }
}

#[test]
fn a_program_with_a_known_destination_gets_its_proxy_alone() {
    let setting = ProxySetting::hold();
    setting.set_system(settings(&["*.local"]));
    let proxies = |url: &str| {
        let env = system().child_env(Some(&Url::parse(url).unwrap()));
        let proxies = env
            .into_iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case("no_proxy"));
        proxies.filter_map(|(_, value)| value).collect::<Vec<_>>()
    };
    assert_eq!(proxies("https://example.com/"), [HTTPS; 6]);
    assert!(proxies("https://printer.local/").is_empty());
}

#[test]
fn the_environment_wins_over_the_system_settings() {
    let setting = ProxySetting::hold();
    setting.set_system(settings(&["excepted.com"]));

    // A list of exceptions alone replaces the one of the settings.
    setting.set_env("no_proxy", "own.com");
    assert!(goes_direct("own.com") && !goes_direct("excepted.com"));
    let env = child_env();
    let own = "localhost,127.0.0.1,::1,own.com".to_owned();
    assert!(env.contains(&("no_proxy", own)) && env.contains(&("https_proxy", HTTPS.to_owned())));

    // A proxy there, for whatever scheme, and nothing of the settings is used.
    drop(setting);
    let setting = ProxySetting::hold();
    setting.set_system(settings(&["excepted.com"]));
    setting.set_env("HTTPS_PROXY", "http://env.corp:1");
    let proxy_for = |url: &str| system().proxy_for(&Url::parse(url).unwrap());
    let env_proxy = Url::parse("http://env.corp:1").ok();
    assert_eq!(proxy_for("https://excepted.com/"), env_proxy);
    assert_eq!(proxy_for("http://example.com/"), None);
    assert_eq!(
        child_env(),
        [("no_proxy", "localhost,127.0.0.1,::1".to_owned())]
    );
}

#[test]
#[ignore = "prints the real settings of this Mac, to compare with `scutil --proxy`"]
fn print_the_system_settings() {
    println!("{:#?}", SystemProxy::read());
}
