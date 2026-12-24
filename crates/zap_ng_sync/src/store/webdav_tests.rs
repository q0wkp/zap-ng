// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use http_client::proxy::test_util::{assert_follows_the_setting, install_crypto_provider};

use super::super::tests::following_the_setting;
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
