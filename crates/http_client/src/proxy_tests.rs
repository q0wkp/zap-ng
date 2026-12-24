//! `proxy` 模块的单元测试。

use super::test_util::{
    ProxySetting, REMOTE_URL, TestServer, assert_follows_the_setting, install_crypto_provider,
};
use super::*;

#[test]
fn proxy_mode_from_str_lenient_handles_variants() {
    assert_eq!(ProxyMode::from_str_lenient("system"), ProxyMode::System);
    assert_eq!(ProxyMode::from_str_lenient("SYSTEM"), ProxyMode::System);
    assert_eq!(ProxyMode::from_str_lenient("custom"), ProxyMode::Custom);
    assert_eq!(ProxyMode::from_str_lenient("off"), ProxyMode::Off);
    assert_eq!(ProxyMode::from_str_lenient("disabled"), ProxyMode::Off);
    assert_eq!(ProxyMode::from_str_lenient("none"), ProxyMode::Off);
    // 未知值退回 Off,避免意外走系统代理。
    assert_eq!(ProxyMode::from_str_lenient("wat"), ProxyMode::Off);
}

#[test]
fn proxy_mode_as_str_roundtrip() {
    for mode in [ProxyMode::System, ProxyMode::Custom, ProxyMode::Off] {
        let s = mode.as_str();
        assert_eq!(ProxyMode::from_str_lenient(s), mode);
    }
}

fn environment(vars: &[(&str, &str)]) -> ProxySetting {
    let setting = ProxySetting::hold();
    for (name, value) in vars {
        setting.set_env(name, value);
    }
    setting
}

fn config(mode: ProxyMode) -> ProxyConfig {
    ProxyConfig {
        mode,
        ..Default::default()
    }
}

fn custom(url: &str) -> ProxyConfig {
    ProxyConfig {
        url: url.to_string(),
        ..config(ProxyMode::Custom)
    }
}

/// The proxy `config` chooses for a request to `url`.
fn chosen(config: &ProxyConfig, url: &str) -> Option<String> {
    let url = Url::parse(url).expect("a valid URL");
    config.proxy_for(&url).map(String::from)
}

/// The credentials reqwest reads from the proxy URL that the rule returns.
fn sent_credentials(proxy: &str) -> String {
    let matcher = Matcher::builder().all(proxy).build();
    let intercept = matcher
        .intercept(&"http://example.com".parse().unwrap())
        .expect("a usable proxy URL");
    if let Some((username, password)) = intercept.raw_auth() {
        return format!("{username}:{password}");
    }
    let header = intercept.basic_auth().expect("credentials");
    let encoded = header.to_str().unwrap().strip_prefix("Basic ").unwrap();
    String::from_utf8(BASE64.decode(encoded).unwrap()).unwrap()
}

const THIS_MACHINE: [&str; 9] = [
    "http://localhost:11434/v1",
    "https://LOCALHOST/",
    "http://api.localhost:8080/",
    "http://127.0.0.1:11434/",
    "http://127.8.9.10/",
    "http://[::1]:8080/",
    "http://0.0.0.0:8000/",
    "http://[::]:8000/",
    "http://[::ffff:127.0.0.1]/",
];

#[test]
fn no_proxy_is_used_before_the_settings_are_read() {
    assert_eq!(ProxyConfig::default().mode, ProxyMode::Off);
    assert_eq!(chosen(&ProxyConfig::default(), REMOTE_URL), None);
}

#[test]
fn system_mode_uses_the_proxy_of_the_environment() {
    let _env = environment(&[
        ("HTTP_PROXY", "http://plain.corp:3128"),
        ("HTTPS_PROXY", "tls.corp:3129"),
        ("NO_PROXY", ".internal.corp,192.168.7.0/24"),
    ]);
    let system = config(ProxyMode::System);

    let plain = Some("http://plain.corp:3128/".to_string());
    assert_eq!(chosen(&system, "http://example.com/a"), plain);
    assert_eq!(
        chosen(&system, "https://example.com/a").as_deref(),
        Some("http://tls.corp:3129/")
    );
    for look_alike in ["localhost.example.com", "127.example.com", "128.0.0.1"] {
        assert_eq!(chosen(&system, &format!("http://{look_alike}/")), plain);
    }
    // A host on the local network is another machine.
    assert_eq!(chosen(&system, "http://192.168.1.20:11434/"), plain);

    assert_eq!(chosen(&system, "http://git.internal.corp/"), None);
    assert_eq!(chosen(&system, "http://192.168.7.3/"), None);
}

#[test]
fn system_mode_reaches_this_machine_directly() {
    let _env = environment(&[
        ("HTTP_PROXY", "http://proxy.corp:3128"),
        ("HTTPS_PROXY", "http://proxy.corp:3128"),
    ]);
    for url in THIS_MACHINE {
        assert_eq!(chosen(&config(ProxyMode::System), url), None, "{url}");
    }
}

#[test]
fn system_mode_keeps_the_credentials_of_the_environment() {
    for (userinfo, credentials) in [
        ("user:secret", "user:secret"),
        ("us%40er:p%25%34%3A%2F%23%20%C3%A9", "us@er:p%4:/# \u{e9}"),
        ("user", "user:"),
        (":secret", ":secret"),
    ] {
        for scheme in ["http", "socks5h"] {
            let proxy = format!("{scheme}://{userinfo}@proxy.corp:1080");
            let _env = environment(&[("HTTP_PROXY", &proxy)]);
            let chosen = chosen(&config(ProxyMode::System), "http://example.com/")
                .expect("the proxy of the environment");
            assert!(chosen.starts_with(&format!("{scheme}://")), "{chosen}");
            assert_eq!(sent_credentials(&chosen), credentials, "{proxy}");
        }
    }
}

#[test]
fn custom_mode_reaches_this_machine_and_its_exceptions_directly() {
    let config = ProxyConfig {
        no_proxy: ".internal, 10.0.0.0/8".to_string(),
        ..custom("proxy.corp:8080")
    };
    assert_eq!(
        chosen(&config, "https://example.com/").as_deref(),
        Some("http://proxy.corp:8080/")
    );
    assert_eq!(chosen(&config, "https://git.internal/"), None);
    assert_eq!(chosen(&config, "http://10.1.2.3/"), None);
    for url in THIS_MACHINE {
        assert_eq!(chosen(&config, url), None, "{url}");
    }
}

#[test]
fn custom_mode_sends_the_credentials_of_the_settings() {
    for url in ["http://old:one@proxy.corp:8080", "socks5://proxy.corp"] {
        let config = ProxyConfig {
            username: "us@er".to_string(),
            password: "p%41:/# \u{e9}".to_string(),
            ..custom(url)
        };
        let chosen = chosen(&config, "https://example.com/").expect("the custom proxy");
        assert_eq!(sent_credentials(&chosen), "us@er:p%41:/# \u{e9}", "{url}");
    }
}

#[test]
fn custom_mode_without_a_valid_url_follows_the_system() {
    let _env = environment(&[("HTTP_PROXY", "http://env.corp:3128")]);
    for url in ["", "://not a url", "http://[invalid"] {
        assert_eq!(
            chosen(&custom(url), "http://example.com/").as_deref(),
            Some("http://env.corp:3128/"),
            "{url}"
        );
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
}

fn client() -> FollowingClient {
    install_crypto_provider();
    FollowingClient::new(|config| {
        config
            .client_builder()
            // Reading the system's certificates is slow, and nothing here uses TLS.
            .tls_certs_only(Vec::<reqwest::Certificate>::new())
    })
    .expect("a client")
}

/// The one request that reached `proxy` carries the credentials, and none reached the service.
fn assert_sent_with_credentials(proxy: &TestServer, credentials: &str) {
    let [head] = &proxy.take()[..] else {
        panic!("one request through the proxy")
    };
    assert!(head.starts_with("get http://remote.invalid/far "), "{head}");
    let header = format!("proxy-authorization: basic {}", BASE64.encode(credentials));
    assert!(head.contains(&header.to_lowercase()), "{head}");
}

#[test]
fn the_credentials_go_to_the_proxy_and_not_to_this_machine() {
    let setting = ProxySetting::hold();
    let proxy = TestServer::start();
    let local = TestServer::start();
    let client = client();
    let send = async |url: String| {
        let response = client.current().get(url);
        let response = response.send().await.expect("an answer");
        assert_eq!(response.status(), 200);
    };

    setting.set_env(
        "HTTP_PROXY",
        &format!("http://user:p%40ss@{}", proxy.address()),
    );
    setting.set_mode(ProxyMode::System);
    runtime().block_on(async {
        send(local.url()).await;
        send(REMOTE_URL.to_owned()).await;
    });
    assert_sent_with_credentials(&proxy, "user:p@ss");

    setting.set(ProxyConfig {
        username: "us@er".to_string(),
        password: "secret".to_string(),
        ..custom(&proxy.address().to_string())
    });
    runtime().block_on(async {
        send(local.url()).await;
        send(REMOTE_URL.to_owned()).await;
    });
    assert_sent_with_credentials(&proxy, "us@er:secret");

    let heads = local.take();
    assert_eq!(heads.len(), 2);
    for head in heads {
        assert!(!head.contains("proxy-authorization"), "{head}");
    }
}

/// The connections that a client has open are those of the setting before, and none of them gets a
/// request once the setting has changed.
#[test]
fn no_connection_outlives_the_setting_it_was_made_under() {
    install_crypto_provider();
    let setting = ProxySetting::hold();
    let service = TestServer::start_keeping_connections();
    let first = TestServer::start_keeping_connections();
    let second = TestServer::start_keeping_connections();
    let address = service.address();
    let client = FollowingClient::new(move |config| {
        config.client_builder().resolve("service.invalid", address)
    })
    .expect("a client");
    let url = format!("http://service.invalid:{}/", address.port());
    // One for all, since the connections end with it.
    let runtime = runtime();
    let send = || {
        runtime.block_on(async {
            let response = client.current().get(&url).send().await.expect("an answer");
            assert_eq!(response.status(), 200);
        })
    };
    let proxied = |proxy: &TestServer, password: &str| {
        setting.set(ProxyConfig {
            username: "user".to_string(),
            password: password.to_string(),
            ..custom(&proxy.address().to_string())
        });
    };
    let credentials = |password: &str| {
        let encoded = BASE64.encode(format!("user:{password}"));
        format!("proxy-authorization: basic {encoded}").to_lowercase()
    };

    send();
    send();
    assert_eq!(service.take().len(), 2);
    assert_eq!(service.connections(), 1, "the connection stays open");

    proxied(&first, "one");
    send();
    assert_eq!(service.take(), Vec::<String>::new());
    assert!(first.take()[0].contains(&credentials("one")));

    proxied(&second, "two");
    send();
    assert_eq!(first.take(), Vec::<String>::new());
    assert!(second.take()[0].contains(&credentials("two")));

    setting.set_mode(ProxyMode::Off);
    send();
    assert_eq!(second.take(), Vec::<String>::new());
    let heads = service.take();
    assert_eq!(heads.len(), 1);
    assert!(!heads[0].contains("proxy-authorization"), "{}", heads[0]);
}

#[test]
fn a_request_under_way_when_the_setting_changes_finishes() {
    install_crypto_provider();
    let setting = ProxySetting::hold();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind a local port");
    let url = format!("http://{}/", listener.local_addr().expect("local address"));
    let (finish, wait) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        use std::io::{BufRead as _, BufReader, Write as _};
        let (mut socket, _) = listener.accept().expect("a connection");
        let mut lines = BufReader::new(socket.try_clone().expect("a second handle")).lines();
        while lines
            .next()
            .is_some_and(|line| line.is_ok_and(|line| !line.is_empty()))
        {}
        write!(socket, "HTTP/1.1 200 OK\r\ncontent-length: 8\r\n\r\nhalf").expect("the first half");
        wait.recv().expect("the setting changes");
        write!(socket, "half").expect("the second half");
    });

    let client = client();
    runtime().block_on(async {
        let mut response = client.current().get(url).send().await.expect("an answer");
        assert_eq!(response.chunk().await.unwrap().unwrap(), "half");
        setting.set_custom("proxy.corp:8080");
        // Makes the new client, which drops the old one.
        let _ = client.current();
        finish.send(()).expect("the server waits");
        assert_eq!(response.chunk().await.unwrap().unwrap(), "half");
        assert!(response.chunk().await.unwrap().is_none());
    });
    server.join().expect("the server");
}

#[test]
fn a_client_follows_the_setting_as_long_as_it_lives() {
    let client = client();
    runtime().block_on(assert_follows_the_setting(async |url| {
        let _ = client.current().get(url).send().await;
    }));
}

#[test]
fn the_shared_client_follows_the_setting_as_long_as_it_lives() {
    install_crypto_provider();
    let client = crate::Client::new();
    runtime().block_on(assert_follows_the_setting(async |url| {
        let _ = client.get(url).send().await;
    }));
}

#[test]
fn only_the_proxy_of_the_last_connection_is_noted() {
    let target = |url: &str| Url::parse(url).unwrap();
    let proxy = target("http://proxy.corp:8080");
    let noted = ProxyHost::default();
    assert!(!noted.is("proxy.corp"));

    noted.note(&target("https://example.com/"), Some(&proxy));
    assert!(noted.is("proxy.corp"));
    assert!(noted.is("PROXY.corp"));
    assert!(!noted.is("example.com"));

    noted.note(&target("https://proxy.corp/"), Some(&proxy));
    assert!(!noted.is("proxy.corp"));

    noted.note(&target("https://example.com/"), Some(&proxy));
    noted.note(&target("https://proxy.corp/"), None);
    assert!(!noted.is("proxy.corp"));
}

#[test]
fn set_and_read_global_config_roundtrip() {
    let setting = ProxySetting::hold();
    let cfg = ProxyConfig {
        mode: ProxyMode::Custom,
        url: "http://test-proxy:1234".to_string(),
        username: "u".to_string(),
        password: "p".to_string(),
        no_proxy: "a,b".to_string(),
    };
    setting.set(cfg.clone());
    let read_back = current_proxy_config();
    assert_eq!(read_back.mode, cfg.mode);
    assert_eq!(read_back.url, cfg.url);
    assert_eq!(read_back.username, cfg.username);
    assert_eq!(read_back.password, cfg.password);
    assert_eq!(read_back.no_proxy, cfg.no_proxy);
}

#[test]
fn a_program_gets_the_setting_through_its_environment() {
    let setting = ProxySetting::hold();
    let destination = Url::parse("https://example.com/").unwrap();
    let env = |config: &ProxyConfig| config.child_env(Some(&destination));

    let off = env(&config(ProxyMode::Off));
    assert_eq!(off.len(), 8);
    assert!(off.iter().all(|(_, value)| value.is_none()));

    let custom = env(&ProxyConfig {
        username: "us@er".to_string(),
        password: "p:w".to_string(),
        no_proxy: " .internal, 10.0.0.0/8,".to_string(),
        ..custom("proxy.corp:8080")
    });
    let value = |name: &str| {
        let (_, value) = custom.iter().find(|(var, _)| *var == name).unwrap();
        value.as_deref().unwrap()
    };
    assert_eq!(value("https_proxy"), "http://us%40er:p%3Aw@proxy.corp:8080");
    assert_eq!(value("ALL_PROXY"), value("https_proxy"));
    assert_eq!(
        value("no_proxy"),
        "localhost,127.0.0.1,::1,.internal,10.0.0.0/8"
    );

    setting.set_env("https_proxy", "http://env.corp:3128");
    setting.set_env("no_proxy", ".internal");
    let system = config(ProxyMode::System);
    let exceptions = Some("localhost,127.0.0.1,::1,.internal".to_string());
    let for_destination = env(&system);
    assert!(for_destination.contains(&("https_proxy", Some("http://env.corp:3128".to_string()))));
    assert!(for_destination.contains(&("no_proxy", exceptions.clone())));
    // Without a destination the program is left to read the proxy variables itself.
    assert_eq!(
        system.child_env(None),
        [("no_proxy", exceptions.clone()), ("NO_PROXY", exceptions)]
    );
    setting.set_env("no_proxy", "a.example, *");
    assert!(env(&system).contains(&("no_proxy", Some("*".to_string()))));
}

#[test]
fn a_program_is_told_the_port_of_the_proxy() {
    for (proxy, value) in [
        ("proxy.corp", "http://proxy.corp:80"),
        ("http://proxy.corp:80", "http://proxy.corp:80"),
        ("https://us:pw@proxy.corp", "https://us:pw@proxy.corp:443"),
        ("socks5h://[2001:db8::1]", "socks5h://[2001:db8::1]:1080"),
    ] {
        let env = custom(proxy).child_env(None);
        assert!(
            env.contains(&("http_proxy", Some(value.to_string()))),
            "{env:?}"
        );
    }
}

/// Runs `program` with the environment the setting gives it, whatever comes of it.
fn run(program: &str, args: &[&str], url: &str) {
    let mut command = command::blocking::Command::new(program);
    command.args(args).arg(url).stdin(command::Stdio::null());
    for (name, value) in current_proxy_config().child_env(Url::parse(url).ok().as_ref()) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let _ = command.output().expect("the program runs");
}

#[test]
fn curl_and_git_follow_the_setting() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for (program, args) in [
        ("curl", &["-q", "-sS", "--max-time", "20"][..]),
        ("git", &["ls-remote"][..]),
    ] {
        if !std::env::split_paths(&path).any(|dir| dir.join(program).is_file()) {
            eprintln!("skipped: {program} is not installed");
            continue;
        }
        runtime().block_on(assert_follows_the_setting(async |url| {
            run(program, args, &url);
        }));
    }
}
