// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::time::{Duration, UNIX_EPOCH};

use http_client::proxy::test_util::{assert_follows_the_setting, install_crypto_provider};

use super::super::tests::{following_the_setting, without_proxy};
use super::*;

fn store(path_style: bool, prefix: &str) -> S3Store {
    store_with(path_style, prefix, without_proxy())
}

fn store_with(path_style: bool, prefix: &str, http: HttpClient) -> S3Store {
    S3Store::new(
        S3Config {
            endpoint: "https://s3.amazonaws.com".into(),
            region: "us-east-1".into(),
            bucket: "examplebucket".into(),
            prefix: prefix.into(),
            access_key_id: "AKIAIOSFODNN7EXAMPLE".into(),
            secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
            path_style,
        },
        http,
    )
    .unwrap()
}

/// AWS's worked example "GET Object" in "Signature Calculations for the Authorization Header: Transferring
/// Payload in a Single Chunk (AWS Signature Version 4)", Amazon S3 API Reference: the signature is the one
/// printed there.
#[test]
fn sigv4_matches_aws_example() {
    let s = store(false, "");
    let url = s.object_url("test.txt").unwrap();
    assert_eq!(
        url.as_str(),
        "https://examplebucket.s3.amazonaws.com/test.txt"
    );
    let time = UNIX_EPOCH + Duration::from_secs(1_369_353_600); // 20130524T000000Z
    let headers = vec![
        ("range".to_string(), "bytes=0-9".to_string()),
        (
            "x-amz-content-sha256".to_string(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".to_string(),
        ),
    ];
    let signed = s.sign("GET", url.as_str(), &headers, b"", time).unwrap();
    let auth = &signed.iter().find(|(n, _)| n == "authorization").unwrap().1;
    assert_eq!(
        auth,
        concat!(
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, ",
            "SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, ",
            "Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        )
    );
    assert!(
        signed
            .iter()
            .any(|(n, v)| n == "x-amz-date" && v == "20130524T000000Z")
    );
}

#[test]
fn urls() {
    let s = store(true, "zap-ng/drive/");
    assert_eq!(
        s.object_url("objects/a.bin").unwrap().as_str(),
        "https://s3.amazonaws.com/examplebucket/zap-ng/drive/objects/a.bin"
    );
    let s = store(false, "zap-ng");
    assert_eq!(
        s.object_url("k").unwrap().as_str(),
        "https://examplebucket.s3.amazonaws.com/zap-ng/k"
    );
}

/// The ListObjectsV2 response of the S3 API Reference, with a prefix and a continuation token.
#[test]
fn parses_list_objects_v2() {
    let body = r#"<?xml version="1.0" encoding="UTF-8"?>
<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
  <Name>bucket</Name>
  <Prefix>zap-ng/objects/</Prefix>
  <KeyCount>2</KeyCount>
  <MaxKeys>1000</MaxKeys>
  <IsTruncated>true</IsTruncated>
  <NextContinuationToken>1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=</NextContinuationToken>
  <Contents>
    <Key>zap-ng/objects/a.bin</Key>
    <LastModified>2026-11-29T23:48:30.000Z</LastModified>
    <ETag>&quot;599bab3ed2c697f1d26842727561fd94&quot;</ETag>
    <Size>857</Size>
    <StorageClass>STANDARD</StorageClass>
  </Contents>
  <Contents>
    <Key>zap-ng/objects/b.bin</Key>
    <ETag>"9b2cf535f27731c974343645a3985328"</ETag>
  </Contents>
</ListBucketResult>"#;
    let (listed, next) = parse_list(body, "zap-ng/").unwrap();
    assert_eq!(
        listed,
        vec![
            Listed {
                key: "objects/a.bin".into(),
                version: Version("\"599bab3ed2c697f1d26842727561fd94\"".into()),
            },
            Listed {
                key: "objects/b.bin".into(),
                version: Version("\"9b2cf535f27731c974343645a3985328\"".into()),
            },
        ]
    );
    assert_eq!(
        next.as_deref(),
        Some("1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=")
    );
    let (_, next) = parse_list(
        "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>",
        "",
    )
    .unwrap();
    assert_eq!(next, None);
}

#[tokio::test]
async fn the_client_follows_the_proxy_setting() {
    install_crypto_provider();
    let store = store_with(true, "", following_the_setting());
    assert_follows_the_setting(async |url| {
        let _ = (store.http)().get(url).send().await;
    })
    .await;
}
