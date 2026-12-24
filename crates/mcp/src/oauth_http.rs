// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The HTTP client of the OAuth flow: discovery, registration and tokens.
//!
//! `AuthorizationManager::new` of rmcp makes a client of its own, which knows only the proxy variables
//! of the environment. This one follows the proxy setting and keeps what rmcp's client guards (its
//! `ReqwestOAuthHttpClient` and `MetadataAddressResolver`): the servers that a discovered document
//! names may not lie at an internal address, unless the MCP server itself lies at one of that kind.
//! The names in the documents are checked by rmcp; the addresses are checked here.
//!
//! Through an HTTP or `socks5h` proxy the proxy looks the names up, so only an address written into a
//! URL can be checked. The proxy itself may lie anywhere.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs as _};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use http_client::proxy::{FollowingClient, ProxyHost};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use rmcp::transport::auth::{
    OAuthHttpClient, OAuthHttpClientFuture, OAuthHttpRedirectPolicy, OAuthHttpRequest,
};
use url::{Host, Url};

const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BODY_BYTES: usize = 1024 * 1024;
const MAX_REDIRECTS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddressClass {
    Public,
    Loopback,
    Private,
    /// Link-local with the metadata services of clouds, multicast and the reserved ranges.
    Blocked,
}

impl AddressClass {
    fn of(address: IpAddr) -> Self {
        match address {
            IpAddr::V4(v4) => Self::of_v4(v4),
            IpAddr::V6(v6) => match embedded_ipv4(v6) {
                Some(v4) => Self::of_v4(v4),
                None => Self::of_v6(v6),
            },
        }
    }

    fn of_v4(address: Ipv4Addr) -> Self {
        let [a, b, ..] = address.octets();
        let shared = a == 100 && (64..=127).contains(&b);
        let benchmark = a == 198 && matches!(b, 18 | 19);
        if address.is_loopback() {
            Self::Loopback
        } else if address.is_private() || shared {
            Self::Private
        } else if a == 0
            || address.is_link_local()
            || address.is_broadcast()
            || address.is_multicast()
            || benchmark
        {
            Self::Blocked
        } else {
            Self::Public
        }
    }

    fn of_v6(address: Ipv6Addr) -> Self {
        let segments = address.segments();
        let teredo = segments[..2] == [0x2001, 0];
        let local_nat64 = segments[..3] == [0x64, 0xff9b, 1];
        if address.is_loopback() {
            Self::Loopback
        } else if address.is_unique_local() {
            Self::Private
        } else if address.is_unspecified()
            || address.is_multicast()
            || address.is_unicast_link_local()
            || teredo
            || local_nat64
        {
            Self::Blocked
        } else {
            Self::Public
        }
    }
}

/// The IPv4 address inside an IPv4-mapped, IPv4-compatible, NAT64 or 6to4 address.
fn embedded_ipv4(address: Ipv6Addr) -> Option<Ipv4Addr> {
    let [a, b, c, d, e, f, g, h] = address.segments();
    let v4 = |high: u16, low: u16| Ipv4Addr::from((u32::from(high) << 16) | u32::from(low));
    match [a, b, c, d, e, f] {
        [0, 0, 0, 0, 0, 0xffff] | [0x64, 0xff9b, 0, 0, 0, 0] => Some(v4(g, h)),
        [0, 0, 0, 0, 0, 0] if !address.is_loopback() && !address.is_unspecified() => Some(v4(g, h)),
        [0x2002, ..] => Some(v4(b, c)),
        _ => None,
    }
}

fn literal_address(url: &Url) -> Option<IpAddr> {
    match url.host()? {
        Host::Ipv4(v4) => Some(v4.into()),
        Host::Ipv6(v6) => Some(v6.into()),
        Host::Domain(_) => None,
    }
}

/// Which addresses the requests for one MCP server may go to.
#[derive(Clone)]
struct AddressRules {
    /// The class of the MCP server's own address where its URL shows it. The answers of DNS for its
    /// name don't count, since the server's owner controls them.
    server_class: Option<AddressClass>,
    server_address: Option<IpAddr>,
}

impl AddressRules {
    fn new(server: &Url) -> Self {
        let server_address = literal_address(server);
        let is_localhost = server.host_str().is_some_and(|host| {
            let host = host.trim_end_matches('.');
            host == "localhost" || host.ends_with(".localhost")
        });
        Self {
            server_class: match server_address {
                Some(address) => Some(AddressClass::of(address)),
                None => is_localhost.then_some(AddressClass::Loopback),
            },
            server_address,
        }
    }

    fn allow(&self, address: IpAddr) -> bool {
        match AddressClass::of(address) {
            AddressClass::Public => true,
            class @ (AddressClass::Loopback | AddressClass::Private) => {
                self.server_class == Some(class)
            }
            AddressClass::Blocked => false,
        }
    }

    /// Checks an address written into the URL, which is connected to without a lookup.
    fn allow_url(&self, url: &Url) -> bool {
        literal_address(url)
            .is_none_or(|address| self.server_address == Some(address) || self.allow(address))
    }
}

/// Looks names up for one client, whose proxy may be at an address that the rules refuse.
struct Resolver {
    rules: AddressRules,
    proxy: ProxyHost,
}

impl Resolve for Resolver {
    fn resolve(&self, name: Name) -> Resolving {
        let rules = self.rules.clone();
        let host = name.as_str().to_owned();
        let is_proxy = self.proxy.is(&host);
        Box::pin(async move {
            let lookup = host.clone();
            let found = tokio::task::spawn_blocking(move || (lookup.as_str(), 0).to_socket_addrs())
                .await??;
            let allowed: Vec<SocketAddr> = found
                .filter(|address| is_proxy || rules.allow(address.ip()))
                .collect();
            if allowed.is_empty() {
                log::warn!("MCP OAuth: every address of `{host}` is refused");
                return Err(format!(
                    "no address of `{host}` is allowed for OAuth requests from this server"
                )
                .into());
            }
            Ok(Box::new(allowed.into_iter()) as Addrs)
        })
    }
}

fn refused(url: &Url) -> String {
    format!("OAuth request to `{url}` refused: its address is not allowed for this server")
}

pub(crate) struct OAuthHttp {
    follow_redirects: FollowingClient,
    stop_redirects: FollowingClient,
    rules: AddressRules,
}

impl OAuthHttp {
    /// The client for the OAuth flow of the MCP server at `server`.
    pub(crate) fn new(server: &Url) -> reqwest::Result<Self> {
        let rules = AddressRules::new(server);
        let redirect_rules = rules.clone();
        let follow = move || {
            let rules = redirect_rules.clone();
            Policy::custom(move |attempt| {
                if !rules.allow_url(attempt.url()) {
                    let error = refused(attempt.url());
                    attempt.error(error)
                } else if attempt.previous().len() > MAX_REDIRECTS {
                    attempt.error("too many redirects")
                } else {
                    attempt.follow()
                }
            })
        };
        Ok(Self {
            follow_redirects: client(rules.clone(), follow)?,
            stop_redirects: client(rules.clone(), Policy::none)?,
            rules,
        })
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "follows the setting through a proxy that also notes its name"
)]
fn client(
    rules: AddressRules,
    redirects: impl Fn() -> Policy + Send + Sync + 'static,
) -> reqwest::Result<FollowingClient> {
    FollowingClient::new(move |config| {
        let resolver = Resolver {
            rules: rules.clone(),
            proxy: ProxyHost::default(),
        };
        reqwest::Client::builder()
            .proxy(resolver.proxy.proxy(config))
            .dns_resolver(Arc::new(resolver))
            .timeout(TIMEOUT)
            .redirect(redirects())
    })
}

impl OAuthHttpClient for OAuthHttp {
    fn execute(&self, request: OAuthHttpRequest) -> OAuthHttpClientFuture<'_> {
        Box::pin(async move {
            let client = match request.redirect_policy {
                OAuthHttpRedirectPolicy::Follow => &self.follow_redirects,
                // `Stop`, and whatever rmcp may add: a redirect is followed only when asked for.
                _ => &self.stop_redirects,
            }
            .current();
            let request = reqwest::Request::try_from(request.request)?;
            if !self.rules.allow_url(request.url()) {
                return Err(refused(request.url()).into());
            }
            let response = client.execute(request).await?;

            let mut answer = oauth2::http::Response::builder()
                .status(response.status())
                .version(response.version());
            for (name, value) in response.headers() {
                answer = answer.header(name, value);
            }
            let mut body = Vec::new();
            let mut chunks = response.bytes_stream();
            while let Some(chunk) = chunks.next().await {
                let chunk = chunk?;
                if chunk.len() > MAX_RESPONSE_BODY_BYTES - body.len() {
                    return Err(format!(
                        "the OAuth response is larger than {MAX_RESPONSE_BODY_BYTES} bytes"
                    )
                    .into());
                }
                body.extend_from_slice(&chunk);
            }
            Ok(answer.body(body)?)
        })
    }
}

#[cfg(test)]
#[path = "oauth_http_tests.rs"]
mod tests;
