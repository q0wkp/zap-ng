// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Mutex;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

use super::*;

/// Answers every request on a port of this machine with `response`, and returns the address.
async fn serve(response: &'static str) -> String {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).await;
            let _ = stream.write_all(response.as_bytes()).await;
        }
    });
    format!("http://{address}/releases/download/v1.0.0/file")
}

#[tokio::test]
async fn a_file_is_written_as_it_comes_and_counted() {
    let url = serve("HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nhello").await;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file");
    let seen = Mutex::new(Vec::new());
    GitHubReleases
        .download(&url, &path, &|received, total| {
            seen.lock().unwrap().push((received, total));
        })
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.first(), Some(&(0, Some(5))));
    assert_eq!(seen.last(), Some(&(5, Some(5))));
}

#[tokio::test]
async fn a_file_the_release_lacks_is_told_from_a_failed_download() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file");
    let url = serve("HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
    let error = GitHubReleases
        .download(&url.await, &path, &|_, _| {})
        .await
        .unwrap_err();
    assert!(is_not_published(&error), "{error:#}");

    // Cut short.
    let url = serve("HTTP/1.1 200 OK\r\ncontent-length: 50\r\nconnection: close\r\n\r\nhello");
    let error = GitHubReleases
        .download(&url.await, &path, &|_, _| {})
        .await
        .unwrap_err();
    assert!(!is_not_published(&error), "{error:#}");
    assert!(
        matches!(
            error.downcast_ref::<ReleaseDownloadError>(),
            Some(ReleaseDownloadError::Failed { .. })
        ),
        "{error:#}"
    );
}

/// Downloads from the release `ZAP_NG_TEST_RELEASE_TAG` on GitHub, or from the newest one:
/// `cargo test -p zap_ng_components -- --ignored live_`.
#[tokio::test]
#[ignore = "needs the network"]
async fn live_a_release_is_downloaded_verified_and_stored() {
    use crate::{Component, Signature, Store, Verification};

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let directory = tempfile::tempdir().unwrap();
    let store = Store::new(directory.path().join("components"));
    let tag = std::env::var("ZAP_NG_TEST_RELEASE_TAG").ok();
    for package in Component::SshExtension.packages() {
        let obtained = store
            .obtain(
                &package,
                tag.as_deref(),
                Signature::Required,
                &GitHubReleases,
                &|_, _| {},
            )
            .await
            .unwrap();
        println!(
            "{package:?}: {} ({} bytes)",
            obtained.package.tag, obtained.package.size
        );
        assert!(obtained.is_stored());
        let tag = &obtained.package.tag;
        let published = store.published(&package, tag, &GitHubReleases).await;
        let (file, verification) = store.compare(&package, tag, &published).unwrap();
        assert_eq!(verification, Verification::Verified);
        assert_eq!(file.usable(), Some(obtained.package.clone()));
    }
}
