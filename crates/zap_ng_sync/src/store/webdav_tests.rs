// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::{Arc, Mutex};

use http_client::proxy::test_util::{assert_follows_the_setting, install_crypto_provider};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::super::tests::{following_the_setting, without_proxy};
use super::*;

/// A PROPFIND answer as Nextcloud sends it: full paths, percent-encoded, the folder itself first.
#[test]
fn parses_propfind() {
    let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:s="http://sabredav.org/ns" xmlns:oc="http://owncloud.org/ns">
 <d:response>
  <d:href>/remote.php/dav/files/me/Zap%20NG/</d:href>
  <d:propstat><d:prop><d:getetag>&quot;692a1f&quot;</d:getetag><d:resourcetype><d:collection/></d:resourcetype></d:prop>
  <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response>
  <d:href>/remote.php/dav/files/me/Zap%20NG/objects/</d:href>
  <d:propstat><d:prop><d:getetag>&quot;692a20&quot;</d:getetag><d:resourcetype><d:collection/></d:resourcetype></d:prop>
  <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response>
  <d:href>/remote.php/dav/files/me/Zap%20NG/keyinfo.json</d:href>
  <d:propstat><d:prop><d:getetag>&quot;7d1a2b3c&quot;</d:getetag><d:resourcetype/></d:prop>
  <d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
</d:multistatus>"#;
    let entries = parse_propfind(body, "/remote.php/dav/files/me/Zap%20NG/").unwrap();
    assert_eq!(
        entries,
        vec![
            ("objects/".to_string(), Some("\"692a20\"".to_string()), true),
            (
                "keyinfo.json".to_string(),
                Some("\"7d1a2b3c\"".to_string()),
                false
            ),
        ]
    );
}

/// Apache mod_dav answers with full URLs and the `D:` prefix, and marks files with an empty resourcetype.
#[test]
fn parses_propfind_with_full_urls() {
    let body = r#"<D:multistatus xmlns:D="DAV:">
<D:response><D:href>https://dav.example.com/zap/manifest.json</D:href>
<D:propstat><D:prop><D:getetag>"1-2"</D:getetag><D:resourcetype></D:resourcetype></D:prop></D:propstat></D:response>
</D:multistatus>"#;
    let entries = parse_propfind(body, "/zap/").unwrap();
    assert_eq!(
        entries,
        vec![(
            "manifest.json".to_string(),
            Some("\"1-2\"".to_string()),
            false
        )]
    );
}

#[tokio::test]
async fn the_client_follows_the_proxy_setting() {
    install_crypto_provider();
    let store = WebDavStore::new(
        WebDavConfig {
            url: "http://cloud.invalid/dav".into(),
            username: String::new(),
            password: String::new(),
        },
        following_the_setting(),
    )
    .unwrap();
    assert_follows_the_setting(async |url| {
        let url = Url::parse(&url).unwrap();
        let _ = store.request(Method::GET, url).send().await;
    })
    .await;
}

#[test]
fn a_weak_etag_is_not_sent_as_a_condition() {
    assert!(is_strong(r#""1a-5f""#));
    assert!(!is_strong(r#"W/"1a-5f""#));
}

/// The URL of a server that answers each request (its method, path, header lines and body) with the status, ETag
/// and body that `answer` gives.
async fn serve(
    mut answer: impl FnMut(&str, &str, &str, &str) -> (&'static str, String, String) + Send + 'static,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/dav/", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            let (head, body) = loop {
                let read = stream.read(&mut buffer).await.unwrap();
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let head = head.to_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .map_or(0, |length| length.parse().unwrap());
                if body.len() == length {
                    break (head, body.to_string());
                }
            };
            let mut words = head.split(' ');
            let (method, path) = (words.next().unwrap(), words.next().unwrap());
            let (status, etag, content) = answer(method, path, &head, &body);
            let answer = format!(
                "HTTP/1.1 {status}\r\netag: {etag}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{content}",
                content.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    url
}

fn store_at(url: String) -> WebDavStore {
    install_crypto_provider();
    let config = WebDavConfig {
        url,
        username: String::new(),
        password: String::new(),
    };
    WebDavStore::new(config, without_proxy()).unwrap()
}

#[tokio::test]
async fn a_write_makes_the_folder_it_misses() {
    // As Apache and as SabreDAV (Nextcloud) say that the folder is not there.
    for missing in ["409 Conflict", "404 Not Found"] {
        let folders = Arc::new(Mutex::new(vec!["/dav/".to_string()]));
        let made = folders.clone();
        let url = serve(move |method, path, _, _| {
            let folder = &path[..=path.rfind('/').unwrap()];
            let mut made = made.lock().unwrap();
            let known = made.iter().any(|made| made == folder);
            let status = match method {
                "mkcol" if known => "405 Method Not Allowed",
                "mkcol" => {
                    made.push(folder.to_string());
                    "201 Created"
                }
                "put" if known => "201 Created",
                "put" => missing,
                _ => "404 Not Found",
            };
            (status, String::new(), String::new())
        })
        .await;
        store_at(url)
            .put("ssh/profiles.json", b"{}".to_vec(), Precondition::Absent)
            .await
            .unwrap();
        assert!(folders.lock().unwrap().contains(&"/dav/ssh/".to_string()));
    }
}

/// A server that keeps one value, whose answers are compressed on the way: the ETag it passes on is not the one it
/// compares.
async fn server_that_changes_etags(value: Arc<Mutex<String>>) -> String {
    serve(move |method, _, head, body| {
        let mut value = value.lock().unwrap();
        let etag = format!("{:x}", value.len());
        let refused = head
            .lines()
            .find_map(|line| line.strip_prefix("if-match: "))
            .is_some_and(|asked| asked != format!("\"{etag}\""));
        match method {
            _ if refused => ("412 Precondition Failed", String::new(), String::new()),
            "get" if value.is_empty() => ("404 Not Found", String::new(), String::new()),
            "get" => ("200 OK", format!("\"{etag}-gzip\""), value.clone()),
            _ => {
                *value = body.to_string();
                ("204 No Content", String::new(), String::new())
            }
        }
    })
    .await
}

#[tokio::test]
async fn a_server_that_refuses_its_own_etag_is_no_conflict() {
    let value = Arc::new(Mutex::new("one".to_string()));
    let store = store_at(server_that_changes_etags(value.clone()).await);
    let read = store.get("a").await.unwrap().unwrap();

    let written = store
        .put(
            "a",
            b"three".to_vec(),
            Precondition::Matches(read.version.clone()),
        )
        .await
        .unwrap();
    assert_eq!(*value.lock().unwrap(), "three");

    // What another device wrote since is still told.
    let stale = Precondition::Matches(read.version);
    let result = store.put("a", b"four".to_vec(), stale.clone()).await;
    assert!(matches!(result, Err(StoreError::Conflict)));
    let result = store.delete("a", stale).await;
    assert!(matches!(result, Err(StoreError::Conflict)));
    assert_eq!(*value.lock().unwrap(), "three");

    store
        .delete("a", Precondition::Matches(written))
        .await
        .unwrap();
    assert_eq!(*value.lock().unwrap(), "");
}
