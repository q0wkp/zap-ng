// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::net::TcpListener;

use super::*;

fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

/// A proxy that accepts one connection and runs `serve` on it.
fn proxy(serve: impl FnOnce(TcpStream) + Send + 'static) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || serve(listener.accept().unwrap().0));
    port
}

fn request(kind: ProxyKind, proxy_port: u16) -> ProxyRequest {
    ProxyRequest {
        kind,
        proxy_host: "127.0.0.1".into(),
        proxy_port,
        host: "web.lan".into(),
        port: 22,
    }
}

#[test]
fn the_arguments_name_the_proxy_and_the_host() {
    let parsed = ProxyRequest::parse(&args(&["socks5", "proxy", "1080", "web.lan", "22"])).unwrap();
    assert_eq!(parsed.kind, ProxyKind::Socks5);
    assert_eq!(
        (parsed.proxy_host.as_str(), parsed.proxy_port),
        ("proxy", 1080)
    );
    assert_eq!((parsed.host.as_str(), parsed.port), ("web.lan", 22));
    assert!(ProxyRequest::parse(&args(&["ftp", "proxy", "1080", "web.lan", "22"])).is_err());
    assert!(ProxyRequest::parse(&args(&["http", "proxy", "x", "web.lan", "22"])).is_err());
    assert!(ProxyRequest::parse(&args(&["http", "proxy", "8080", "web.lan"])).is_err());
}

#[test]
fn a_socks5_proxy_is_asked_for_the_host_by_name() {
    let port = proxy(|mut stream| {
        let mut greeting = [0u8; 3];
        stream.read_exact(&mut greeting).unwrap();
        assert_eq!(greeting, [5, 1, 0]);
        stream.write_all(&[5, 0]).unwrap();
        let mut request = [0u8; 5 + 7 + 2];
        stream.read_exact(&mut request).unwrap();
        assert_eq!(&request[..5], &[5, 1, 0, 3, 7]);
        assert_eq!(&request[5..12], b"web.lan");
        assert_eq!(&request[12..], &22u16.to_be_bytes());
        stream.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
        stream.write_all(b"SSH-2.0-test\r\n").unwrap();
    });
    let mut stream = request(ProxyKind::Socks5, port).connect().unwrap();
    let mut banner = String::new();
    stream.read_to_string(&mut banner).unwrap();
    assert_eq!(banner, "SSH-2.0-test\r\n");
}

#[test]
fn a_socks5_refusal_says_why() {
    let port = proxy(|mut stream| {
        let mut greeting = [0u8; 3];
        stream.read_exact(&mut greeting).unwrap();
        stream.write_all(&[5, 0]).unwrap();
        let mut request = [0u8; 14];
        stream.read_exact(&mut request).unwrap();
        stream.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
    });
    let error = request(ProxyKind::Socks5, port).connect().unwrap_err();
    assert_eq!(
        error.to_string(),
        "the proxy refused the connection: connection refused"
    );
}

#[test]
fn an_http_proxy_is_asked_to_connect_and_nothing_after_its_reply_is_lost() {
    let port = proxy(|mut stream| {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            head.push(byte[0]);
        }
        assert!(head.starts_with(b"CONNECT web.lan:22 HTTP/1.1\r\nHost: web.lan:22\r\n"));
        // The host's first bytes arrive in the same write as the reply.
        stream
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\nSSH-2.0-test\r\n")
            .unwrap();
    });
    let mut stream = request(ProxyKind::Http, port).connect().unwrap();
    let mut banner = String::new();
    stream.read_to_string(&mut banner).unwrap();
    assert_eq!(banner, "SSH-2.0-test\r\n");
}

#[test]
fn an_http_refusal_gives_the_status_line() {
    let port = proxy(|mut stream| {
        let mut buffer = [0u8; 256];
        let _ = stream.read(&mut buffer).unwrap();
        stream.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").unwrap();
    });
    let error = request(ProxyKind::Http, port).connect().unwrap_err();
    assert_eq!(
        error.to_string(),
        "the proxy refused the connection: HTTP/1.1 403 Forbidden"
    );
}

#[test]
fn bytes_are_carried_both_ways() {
    let port = proxy(|mut stream| {
        let mut received = [0u8; 5];
        stream.read_exact(&mut received).unwrap();
        assert_eq!(&received, b"hello");
        stream.write_all(b"world").unwrap();
    });
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut output = Vec::new();
    relay(stream, io::Cursor::new(b"hello".to_vec()), &mut output).unwrap();
    assert_eq!(output, b"world");
}

#[test]
fn another_first_argument_is_not_the_helper() {
    assert_eq!(run_if_proxy_helper(args(&["zap-ng", "--version"])), None);
    assert_eq!(run_if_proxy_helper(args(&["zap-ng"])), None);
    assert_eq!(
        run_if_proxy_helper(args(&["zap-ng", "ssh-proxy", "bad"])),
        Some(1)
    );
}
