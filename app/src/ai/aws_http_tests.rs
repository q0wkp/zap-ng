// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use http_client::current_proxy_config;
use http_client::proxy::test_util::{
    ProxySetting, REMOTE_URL, TestServer, assert_follows_the_setting, install_crypto_provider,
};

use super::*;

fn get(url: &str) -> HttpRequest {
    HttpRequest::get(url).expect("a valid request")
}

#[tokio::test]
async fn sdk_requests_follow_the_proxy_setting() {
    install_crypto_provider();
    assert_follows_the_setting(async |url| {
        let _ = send(get(&url), None).await;
    })
    .await;
}

#[tokio::test]
async fn a_request_and_its_answer_arrive_whole() {
    install_crypto_provider();
    let _setting = ProxySetting::hold();
    let server = TestServer::start();
    let mut request = HttpRequest::new(SdkBody::from("Action=Test"));
    request.set_method("POST").expect("a method");
    request.set_uri(server.url()).expect("a URL");
    request.headers_mut().insert("x-amz-test", "1");

    let response = send(request, Some(Duration::from_secs(5)))
        .await
        .expect("an answer");

    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(response.headers().get("content-length"), Some("0"));
    let [head] = &server.take()[..] else {
        panic!("one request")
    };
    assert!(head.starts_with("post /near "), "{head}");
    assert!(head.contains("x-amz-test: 1"), "{head}");
    assert!(head.contains("content-length: 11"), "{head}");
}

#[test]
fn the_metadata_services_are_reached_directly() {
    let setting = ProxySetting::hold();
    setting.set_custom("http://proxy.corp:8080");
    let proxy = |url: &str| proxy_for(&current_proxy_config(), &Url::parse(url).unwrap());

    for url in [
        "http://169.254.169.254/latest/api/token",
        "http://169.254.170.2/v2/credentials",
        "http://[fd00:ec2::254]/latest/api/token",
    ] {
        assert_eq!(proxy(url), None, "{url}");
    }
    assert!(proxy("https://sts.us-east-1.amazonaws.com/").is_some());
    assert!(proxy(REMOTE_URL).is_some());
}
