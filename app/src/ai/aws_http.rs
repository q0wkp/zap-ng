// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The HTTP client of the AWS SDK. The SDK's own knows only the proxy variables of the environment;
//! this one follows the proxy setting. Link-local addresses are reached directly: there lies the
//! metadata service of the cloud machine ZapNG runs on, which no proxy can ask on its behalf.

use std::sync::LazyLock;
use std::time::Duration;

use aws_smithy_runtime_api::client::http::{
    HttpClient, HttpConnector, HttpConnectorFuture, HttpConnectorSettings, SharedHttpConnector,
};
use aws_smithy_runtime_api::client::orchestrator::{HttpRequest, HttpResponse};
use aws_smithy_runtime_api::client::result::ConnectorError;
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponents;
use aws_smithy_types::body::SdkBody;
use http_client::proxy::{FollowingClient, ProxyConfig};
use reqwest::Url;
use url::Host;

/// The connection timeout that the SDK's own client has by default.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(3100);

/// An HTTP client for `aws_config`'s `http_client`.
#[derive(Clone, Debug, Default)]
pub(crate) struct AwsHttpClient;

impl HttpClient for AwsHttpClient {
    fn http_connector(
        &self,
        settings: &HttpConnectorSettings,
        _: &RuntimeComponents,
    ) -> SharedHttpConnector {
        SharedHttpConnector::new(Connector {
            timeout: settings
                .read_timeout()
                .map(|read| read + settings.connect_timeout().unwrap_or(CONNECT_TIMEOUT)),
        })
    }
}

#[derive(Debug)]
struct Connector {
    /// For the whole request, where the SDK limits the wait for an answer.
    timeout: Option<Duration>,
}

impl HttpConnector for Connector {
    fn call(&self, request: HttpRequest) -> HttpConnectorFuture {
        let timeout = self.timeout;
        HttpConnectorFuture::new(async move { send(request, timeout).await })
    }
}

fn is_link_local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(v4)) => v4.is_link_local(),
        // The IPv6 addresses of the services that IPv4 has at 169.254.
        Some(Host::Ipv6(v6)) => {
            v6.is_unicast_link_local() || v6.segments()[..2] == [0xfd00, 0x0ec2]
        }
        Some(Host::Domain(_)) | None => false,
    }
}

fn proxy_for(config: &ProxyConfig, url: &Url) -> Option<Url> {
    if is_link_local(url) {
        return None;
    }
    config.proxy_for(url)
}

#[allow(
    clippy::disallowed_methods,
    reason = "follows the setting through a proxy that leaves out link-local addresses"
)]
static CLIENT: LazyLock<Result<FollowingClient, String>> = LazyLock::new(|| {
    FollowingClient::new(|config| {
        reqwest::Client::builder()
            .proxy(reqwest::Proxy::custom(move |url| proxy_for(&config, url)))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
    })
    .map_err(|error| error.to_string())
});

async fn send(
    request: HttpRequest,
    timeout: Option<Duration>,
) -> Result<HttpResponse, ConnectorError> {
    let client = CLIENT
        .as_ref()
        .map_err(|error| ConnectorError::other(error.clone().into(), None))?
        .current();
    let method = reqwest::Method::from_bytes(request.method().as_bytes())
        .map_err(|error| ConnectorError::user(error.into()))?;
    let body = request
        .body()
        .bytes()
        .ok_or_else(|| ConnectorError::user("a streamed request body is not supported".into()))?
        .to_vec();
    let mut outgoing = client.request(method, request.uri()).body(body);
    for (name, value) in request.headers() {
        outgoing = outgoing.header(name, value);
    }
    if let Some(timeout) = timeout {
        outgoing = outgoing.timeout(timeout);
    }

    let incoming = outgoing.send().await.map_err(connector_error)?;
    let status = incoming.status().as_u16();
    let headers = incoming.headers().clone();
    let body = incoming.bytes().await.map_err(connector_error)?;

    let status = status
        .try_into()
        .map_err(|error| ConnectorError::other(Box::new(error), None))?;
    let mut response = HttpResponse::new(status, SdkBody::from(body));
    for (name, value) in &headers {
        // The SDK reads no header that is not text.
        if let Ok(value) = value.to_str() {
            response
                .headers_mut()
                .try_append(name.as_str().to_owned(), value.to_owned())
                .map_err(|error| ConnectorError::other(error.into(), None))?;
        }
    }
    Ok(response)
}

fn connector_error(error: reqwest::Error) -> ConnectorError {
    if error.is_timeout() {
        ConnectorError::timeout(error.into())
    } else if error.is_builder() {
        ConnectorError::user(error.into())
    } else {
        ConnectorError::io(error.into())
    }
}

#[cfg(test)]
#[path = "aws_http_tests.rs"]
mod tests;
