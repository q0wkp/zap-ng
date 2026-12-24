// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What a test needs to see whether requests follow the proxy setting: servers on this machine that
//! record what reaches them, and the setting itself, held by one test at a time.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use super::{ProxyConfig, ProxyMode, SystemProxy, set_global_proxy_config};

/// A URL that no DNS server knows (RFC 6761), so only a proxy can answer for it.
pub const REMOTE_URL: &str = "http://remote.invalid/far";

/// A server on this machine that records the head of every request, in lower case. It stands in for
/// a proxy or for a service: a plain request gets an empty answer, a tunnel (`CONNECT`) is refused.
pub struct TestServer {
    address: SocketAddr,
    heads: Arc<Mutex<Vec<String>>>,
    connections: Arc<AtomicUsize>,
}

impl TestServer {
    /// A server that closes each connection after its answer.
    pub fn start() -> Self {
        Self::listen(false, false)
    }

    /// A server whose connections stay open for further requests.
    pub fn start_keeping_connections() -> Self {
        Self::listen(true, false)
    }

    /// A proxy that refuses a request without credentials with a 407, which some programs wait for
    /// before they send theirs.
    pub fn start_asking_for_a_login() -> Self {
        Self::listen(false, true)
    }

    fn listen(keep_open: bool, asks_for_login: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a local port");
        let address = listener.local_addr().expect("local address");
        let heads = Arc::new(Mutex::new(Vec::new()));
        let connections = Arc::new(AtomicUsize::new(0));
        let recorded = heads.clone();
        let counted = connections.clone();
        std::thread::spawn(move || {
            for mut socket in listener.incoming().flatten() {
                counted.fetch_add(1, Ordering::SeqCst);
                let recorded = recorded.clone();
                std::thread::spawn(move || {
                    while answer(&mut socket, &recorded, keep_open, asks_for_login) && keep_open {}
                });
            }
        });
        Self {
            address,
            heads,
            connections,
        }
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn url(&self) -> String {
        format!("http://{}/near", self.address)
    }

    /// The connections that were made to this server so far.
    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    /// The requests since the last call.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.heads.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Answers one request, and returns false once the client has gone.
fn answer(
    socket: &mut TcpStream,
    heads: &Mutex<Vec<String>>,
    keep_open: bool,
    asks_for_login: bool,
) -> bool {
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match socket.read(&mut buffer) {
            Ok(0) | Err(_) => return false,
            Ok(read) => request.extend_from_slice(&buffer[..read]),
        }
    }
    let head = String::from_utf8_lossy(&request).to_lowercase();
    let status = if asks_for_login && !head.contains("\r\nproxy-authorization: ") {
        "407 Proxy Authentication Required\r\nproxy-authenticate: Basic realm=\"proxy\""
    } else if head.starts_with("connect ") {
        "502 Bad Gateway"
    } else {
        "200 OK"
    };
    heads
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(head);
    let connection = if keep_open { "keep-alive" } else { "close" };
    write!(
        socket,
        "HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: {connection}\r\n\r\n"
    )
    .is_ok()
}

/// Installs what no client can be built without, as the app does at startup.
pub fn install_crypto_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// What stands in for the system settings, given by the test that holds the setting. Empty otherwise.
static SYSTEM: LazyLock<Mutex<SystemProxy>> = LazyLock::new(Mutex::default);

pub(super) fn system_proxy() -> SystemProxy {
    SYSTEM
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The proxy setting and the proxy variables of the process, held by one test at a time. Off and
/// unset at first, and again when it is dropped.
pub struct ProxySetting(#[expect(dead_code, reason = "held for its lock")] MutexGuard<'static, ()>);

impl ProxySetting {
    pub fn hold() -> Self {
        static LOCK: Mutex<()> = Mutex::new(());
        let setting = Self(LOCK.lock().unwrap_or_else(PoisonError::into_inner));
        setting.reset();
        setting
    }

    pub fn set(&self, config: ProxyConfig) {
        set_global_proxy_config(config);
    }

    pub fn set_mode(&self, mode: ProxyMode) {
        self.set(ProxyConfig {
            mode,
            ..Default::default()
        });
    }

    pub fn set_custom(&self, url: impl Into<String>) {
        self.set(ProxyConfig {
            mode: ProxyMode::Custom,
            url: url.into(),
            ..Default::default()
        });
    }

    pub fn set_env(&self, name: &str, value: &str) {
        // SAFETY: the tests that touch these variables hold the lock.
        unsafe { std::env::set_var(name, value) };
    }

    /// Has `System` find `system` in the place of the settings of this machine.
    pub fn set_system(&self, system: SystemProxy) {
        *SYSTEM.lock().unwrap_or_else(PoisonError::into_inner) = system;
    }

    fn reset(&self) {
        self.set_system(SystemProxy::default());
        set_global_proxy_config(ProxyConfig::default());
        for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"] {
            // SAFETY: as in `set_env`.
            unsafe {
                std::env::remove_var(name);
                std::env::remove_var(name.to_lowercase());
            }
        }
    }
}

impl Drop for ProxySetting {
    fn drop(&mut self) {
        self.reset();
    }
}

/// Checks that `send`, which requests the URL it is given and ignores the outcome, follows the
/// setting through its changes: a remote request goes through the proxy in `Custom` and `System` and
/// not in `Off`, and a request to this machine never does.
pub async fn assert_follows_the_setting(send: impl AsyncFn(String)) {
    let setting = ProxySetting::hold();
    let proxy = TestServer::start();
    let local = TestServer::start();
    let environment = TestServer::start();
    // For the clients of tests that run beside this one: those that read the variables themselves
    // still reach their servers.
    setting.set_env("NO_PROXY", "127.0.0.1");
    setting.set_env("HTTP_PROXY", &environment.address().to_string());

    for mode in [
        ProxyMode::Custom,
        ProxyMode::Off,
        ProxyMode::System,
        ProxyMode::Off,
        ProxyMode::Custom,
    ] {
        match mode {
            ProxyMode::Custom => setting.set_custom(proxy.address().to_string()),
            ProxyMode::System | ProxyMode::Off => setting.set_mode(mode),
        }

        send(local.url()).await;
        assert!(!local.take().is_empty(), "{mode:?}: this machine directly");
        assert_eq!(proxy.take(), Vec::<String>::new(), "{mode:?}");
        assert_eq!(environment.take(), Vec::<String>::new(), "{mode:?}");

        send(REMOTE_URL.to_owned()).await;
        let through = |server: &TestServer| {
            server
                .take()
                .iter()
                .any(|head| head.contains(" http://remote.invalid/far"))
        };
        assert_eq!(through(&proxy), mode == ProxyMode::Custom, "{mode:?}");
        assert_eq!(through(&environment), mode == ProxyMode::System, "{mode:?}");
    }
}
