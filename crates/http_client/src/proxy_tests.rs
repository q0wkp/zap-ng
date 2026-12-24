//! `proxy` 模块的单元测试。
//!
//! reqwest has no API that shows the `Proxy` rules of a `ClientBuilder`, so the choice of a proxy is
//! tested on `proxy_for`, which the rule calls, and the whole way on a small local proxy server.
//!
//! 注意:reqwest 在 `rustls-tls-native-roots-no-provider` features 下,
//! `.build()` 需要一个全局 crypto provider 已安装,否则 panic。生产代码由
//! `app/src/lib.rs::init_common` 安装,单测进程里需要我们自己装上。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::thread::JoinHandle;

use super::*;

static INSTALL_CRYPTO_PROVIDER: Once = Once::new();

/// 在运行 reqwest `.build()` 的测试前调用,仅第一次生效。
fn ensure_crypto_provider() {
    INSTALL_CRYPTO_PROVIDER.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

/// 构造一个不加载任何内置 CA 的 builder,避免在难拿到系统证书的环境里 build 失败。
fn test_builder() -> reqwest::ClientBuilder {
    ensure_crypto_provider();
    reqwest::ClientBuilder::new().tls_certs_only(Vec::<reqwest::Certificate>::new())
}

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

#[test]
fn apply_off_disables_proxy_without_error() {
    let cfg = ProxyConfig {
        mode: ProxyMode::Off,
        ..Default::default()
    };
    let builder = cfg.apply(test_builder());
    let _client = builder.build().expect("Off 模式应可成功 build");
}

#[test]
fn apply_custom_with_valid_url_succeeds() {
    let cfg = ProxyConfig {
        mode: ProxyMode::Custom,
        url: "http://proxy.corp:8080".to_string(),
        ..Default::default()
    };
    let builder = cfg.apply(test_builder());
    let _client = builder
        .build()
        .expect("Custom 模式 + 合法 URL 应可成功 build");
}

#[test]
fn apply_custom_with_basic_auth_succeeds() {
    let cfg = ProxyConfig {
        mode: ProxyMode::Custom,
        url: "http://proxy.corp:8080".to_string(),
        username: "alice".to_string(),
        password: "s3cret".to_string(),
        ..Default::default()
    };
    let builder = cfg.apply(test_builder());
    let _client = builder.build().expect("Custom + auth 应可成功 build");
}

#[test]
fn apply_custom_with_no_proxy_list_succeeds() {
    let cfg = ProxyConfig {
        mode: ProxyMode::Custom,
        url: "http://proxy.corp:8080".to_string(),
        no_proxy: "localhost,127.0.0.1,.internal".to_string(),
        ..Default::default()
    };
    let builder = cfg.apply(test_builder());
    let _client = builder.build().expect("Custom + no_proxy 应可成功 build");
}

/// The proxy variables of the process, held by one test at a time and unset when it ends.
struct ProxyEnv(#[expect(dead_code, reason = "held for its lock")] MutexGuard<'static, ()>);

impl ProxyEnv {
    fn new(vars: &[(&str, &str)]) -> Self {
        static ENV_LOCK: Mutex<()> = Mutex::new(());
        let env = Self(ENV_LOCK.lock().unwrap_or_else(PoisonError::into_inner));
        Self::clear();
        for (name, value) in vars {
            unsafe { std::env::set_var(name, value) };
        }
        env
    }

    fn clear() {
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"] {
            unsafe {
                std::env::remove_var(name);
                std::env::remove_var(name.to_lowercase());
            }
        }
    }
}

impl Drop for ProxyEnv {
    fn drop(&mut self) {
        Self::clear();
    }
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
    let matcher = config.matcher().expect("a mode that may use a proxy");
    proxy_for(&matcher, &Url::parse(url).expect("a valid URL")).map(String::from)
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
    assert!(ProxyConfig::default().reqwest_proxy().is_none());
}

#[test]
fn system_mode_uses_the_proxy_of_the_environment() {
    let _env = ProxyEnv::new(&[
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
    let _env = ProxyEnv::new(&[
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
            let _env = ProxyEnv::new(&[("HTTP_PROXY", &proxy)]);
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
    let _env = ProxyEnv::new(&[("HTTP_PROXY", "http://env.corp:3128")]);
    for url in ["", "://not a url", "http://[invalid"] {
        assert_eq!(
            chosen(&custom(url), "http://example.com/").as_deref(),
            Some("http://env.corp:3128/"),
            "{url}"
        );
    }
}

/// A server that answers one request and returns its head.
fn serve_once() -> (SocketAddr, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a local port");
    let address = listener.local_addr().expect("local address");
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().expect("accept the request");
        let mut request = Vec::new();
        let mut buffer = [0; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            match socket.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => request.extend_from_slice(&buffer[..read]),
            }
        }
        socket
            .write_all(b"HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n")
            .expect("write the response");
        String::from_utf8_lossy(&request).to_lowercase()
    });
    (address, server)
}

/// Sends a request to a remote name and one to this machine: only the first reaches the proxy.
fn assert_only_remote_requests_reach_the_proxy(
    config: &ProxyConfig,
    proxy: JoinHandle<String>,
    credentials: &str,
) {
    let (local, local_server) = serve_once();
    let client = config.apply(test_builder()).build().expect("a client");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        for url in [
            format!("http://{local}/local"),
            "http://remote.test/far".into(),
        ] {
            let response = client.get(url).send().await.expect("an answer");
            assert_eq!(response.status(), 204);
        }
    });

    let local_head = local_server.join().expect("the local server ends");
    assert!(local_head.starts_with("get /local "), "{local_head}");
    assert!(!local_head.contains("proxy-authorization"), "{local_head}");

    let proxied_head = proxy.join().expect("the proxy ends");
    assert!(
        proxied_head.starts_with("get http://remote.test/far "),
        "{proxied_head}"
    );
    let header = format!("proxy-authorization: basic {}", BASE64.encode(credentials));
    assert!(
        proxied_head.contains(&header.to_lowercase()),
        "{proxied_head}"
    );
}

#[test]
fn a_client_in_system_mode_sends_only_remote_requests_to_the_proxy() {
    let (address, proxy) = serve_once();
    let _env = ProxyEnv::new(&[("HTTP_PROXY", &format!("http://user:p%40ss@{address}"))]);
    assert_only_remote_requests_reach_the_proxy(&config(ProxyMode::System), proxy, "user:p@ss");
}

#[test]
fn a_client_in_custom_mode_sends_only_remote_requests_to_the_proxy() {
    let (address, proxy) = serve_once();
    let config = ProxyConfig {
        username: "user".to_string(),
        password: "p@ss".to_string(),
        ..custom(&address.to_string())
    };
    assert_only_remote_requests_reach_the_proxy(&config, proxy, "user:p@ss");
}

#[test]
fn set_and_read_global_config_roundtrip() {
    // 注意:OnceLock 全局,测试间不能假设隔离;这里只验证 set 之后读到的就是写入的。
    let cfg = ProxyConfig {
        mode: ProxyMode::Custom,
        url: "http://test-proxy:1234".to_string(),
        username: "u".to_string(),
        password: "p".to_string(),
        no_proxy: "a,b".to_string(),
    };
    set_global_proxy_config(cfg.clone());
    let read_back = current_proxy_config();
    assert_eq!(read_back.mode, cfg.mode);
    assert_eq!(read_back.url, cfg.url);
    assert_eq!(read_back.username, cfg.username);
    assert_eq!(read_back.password, cfg.password);
    assert_eq!(read_back.no_proxy, cfg.no_proxy);

    // 重置回默认,避免污染其他测试。
    set_global_proxy_config(ProxyConfig::default());
}
