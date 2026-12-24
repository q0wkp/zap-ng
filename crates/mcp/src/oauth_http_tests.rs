// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use http_client::current_proxy_config;
use http_client::proxy::test_util::{
    ProxySetting, TestServer, assert_follows_the_setting, install_crypto_provider,
};
use rmcp::transport::auth::AuthorizationManager;

use super::*;

fn url(url: &str) -> Url {
    Url::parse(url).expect("a valid URL")
}

fn class(address: &str) -> AddressClass {
    AddressClass::of(address.parse().expect("an address"))
}

/// Resolves `name` for the MCP server at `server`, whose proxy is `proxy`.
#[allow(
    clippy::disallowed_methods,
    reason = "follows the setting through its own proxy, as the code under test does"
)]
async fn resolves(server: &str, proxy: Option<&str>, name: &str) -> bool {
    let setting = ProxySetting::hold();
    if let Some(proxy) = proxy {
        setting.set_custom(proxy);
    }
    let resolver = Arc::new(Resolver {
        rules: AddressRules::new(&url(server)),
        proxy: ProxyHost::default(),
    });
    // The rule notes the proxy when it chooses it for a connection.
    let client = reqwest::Client::builder()
        .proxy(resolver.proxy.proxy(current_proxy_config()))
        .dns_resolver(resolver.clone())
        .build()
        .expect("a client");
    let _ = client.get("http://remote.invalid/").send().await;
    resolver
        .resolve(name.parse().expect("a DNS name"))
        .await
        .is_ok()
}

#[test]
fn addresses_are_classed_as_rmcp_does() {
    for address in [
        "93.184.216.34",
        "2606:2800:220:1::1",
        "::ffff:93.184.216.34",
    ] {
        assert_eq!(class(address), AddressClass::Public, "{address}");
    }
    for address in [
        "127.0.0.1",
        "127.9.9.9",
        "::1",
        "::ffff:127.0.0.1",
        "64:ff9b::7f00:1",
    ] {
        assert_eq!(class(address), AddressClass::Loopback, "{address}");
    }
    for address in [
        "10.0.0.1",
        "192.168.1.1",
        "100.64.0.1",
        "fd00::1",
        "2002:0a00:0001::1",
    ] {
        assert_eq!(class(address), AddressClass::Private, "{address}");
    }
    for address in [
        "169.254.169.254",
        "0.0.0.0",
        "255.255.255.255",
        "224.0.0.1",
        "198.18.0.1",
        "::",
        "fe80::1",
        "ff02::1",
        "2001::1",
        "64:ff9b:1::1",
        "::ffff:169.254.169.254",
    ] {
        assert_eq!(class(address), AddressClass::Blocked, "{address}");
    }
}

#[test]
fn an_internal_address_is_allowed_only_for_a_server_at_one_of_its_kind() {
    let public = AddressRules::new(&url("https://mcp.example.com/"));
    let local = AddressRules::new(&url("http://localhost:8080/"));
    let private = AddressRules::new(&url("http://10.0.0.5/"));
    let link_local = AddressRules::new(&url("http://169.254.1.1/"));

    for rules in [&public, &local, &private, &link_local] {
        assert!(rules.allow_url(&url("https://sso.example.com/")));
        assert!(rules.allow_url(&url("https://93.184.216.34/")));
        assert!(!rules.allow_url(&url("http://169.254.169.254/latest/meta-data")));
    }
    assert!(!public.allow_url(&url("http://127.0.0.1/")));
    assert!(!public.allow_url(&url("http://[::1]/")));
    assert!(!public.allow_url(&url("http://10.0.0.9/")));
    assert!(local.allow_url(&url("http://127.0.0.1:9000/")));
    assert!(!local.allow_url(&url("http://10.0.0.9/")));
    assert!(private.allow_url(&url("http://10.0.0.9/")));
    assert!(!private.allow_url(&url("http://127.0.0.1/")));
    // The server's own address, whatever its class.
    assert!(link_local.allow_url(&url("http://169.254.1.1/token")));
}

#[tokio::test]
async fn a_name_at_an_internal_address_is_refused_unless_it_is_the_proxys() {
    install_crypto_provider();
    assert!(!resolves("https://mcp.example.com/", None, "localhost").await);
    assert!(resolves("http://localhost/", None, "localhost").await);

    let proxy = Some("http://localhost:9");
    assert!(resolves("https://mcp.example.com/", proxy, "localhost").await);
    assert!(!resolves("https://mcp.example.com/", proxy, "a.localhost").await);
}

/// A server that answers through a proxy at a name of this machine, with the MCP server elsewhere.
#[tokio::test]
async fn a_proxy_on_this_machine_is_reached_by_its_name() {
    install_crypto_provider();
    let setting = ProxySetting::hold();
    let proxy = TestServer::start();
    setting.set_custom(format!("http://localhost:{}", proxy.address().port()));

    let http = OAuthHttp::new(&url("http://mcp.example.com/")).expect("a client");
    let response = http
        .follow_redirects
        .current()
        .get("http://mcp.example.com/.well-known/oauth-authorization-server")
        .send()
        .await
        .expect("the proxy's answer");
    assert_eq!(response.status(), 200);
    assert_eq!(proxy.take().len(), 1);
}

#[tokio::test]
async fn both_clients_follow_the_proxy_setting() {
    install_crypto_provider();
    let http = OAuthHttp::new(&url("http://localhost/")).expect("clients");
    for client in [&http.follow_redirects, &http.stop_redirects] {
        assert_follows_the_setting(async |url| {
            let _ = client.current().get(url).send().await;
        })
        .await;
    }
}

/// The whole way through rmcp: the discovery requests of an MCP server go to the proxy.
#[tokio::test]
async fn discovery_goes_through_the_proxy() {
    install_crypto_provider();
    let setting = ProxySetting::hold();
    let proxy = TestServer::start();
    setting.set_custom(proxy.address().to_string());

    let server = url("http://mcp.example.com/mcp");
    let http = OAuthHttp::new(&server).expect("clients");
    let manager = AuthorizationManager::new_with_oauth_http_client(server, Arc::new(http))
        .await
        .expect("a manager");
    // The stand-in answers with empty documents.
    let _ = manager.resolve_metadata().await;

    let heads = proxy.take();
    assert!(!heads.is_empty());
    for head in heads {
        assert!(head.contains(" http://mcp.example.com/"), "{head}");
    }
}
