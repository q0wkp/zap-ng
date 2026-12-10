// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Reaching a host through a SOCKS5 or HTTP proxy, as ssh's `ProxyCommand`: ZapNG's binary,
//! started as `<program> ssh-proxy <socks5|http> <proxy host> <proxy port> <host> <port>`,
//! asks the proxy for a connection to the host and then carries ssh's bytes both ways.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};

/// The first argument that makes the binary act as the proxy helper.
pub const PROXY_SUBCOMMAND: &str = "ssh-proxy";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyKind {
    Socks5,
    Http,
}

#[derive(Debug, thiserror::Error)]
pub enum ProxyError {
    #[error("usage: ssh-proxy <socks5|http> <proxy host> <proxy port> <host> <port>")]
    Usage,
    #[error("could not reach the proxy {0}: {1}")]
    Connect(String, io::Error),
    #[error("the proxy refused the connection: {0}")]
    Refused(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// What the helper was asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyRequest {
    pub kind: ProxyKind,
    pub proxy_host: String,
    pub proxy_port: u16,
    pub host: String,
    pub port: u16,
}

impl ProxyRequest {
    /// Reads the arguments after the subcommand.
    pub fn parse(args: &[String]) -> Result<Self, ProxyError> {
        let [kind, proxy_host, proxy_port, host, port] = args else {
            return Err(ProxyError::Usage);
        };
        let kind = match kind.as_str() {
            "socks5" => ProxyKind::Socks5,
            "http" => ProxyKind::Http,
            _ => return Err(ProxyError::Usage),
        };
        Ok(Self {
            kind,
            proxy_host: proxy_host.clone(),
            proxy_port: proxy_port.parse().map_err(|_| ProxyError::Usage)?,
            host: host.clone(),
            port: port.parse().map_err(|_| ProxyError::Usage)?,
        })
    }

    /// Connects to the proxy and has it open a connection to the host. The stream returned
    /// carries the host's bytes from then on.
    pub fn connect(&self) -> Result<TcpStream, ProxyError> {
        let proxy = (self.proxy_host.as_str(), self.proxy_port);
        let mut stream = TcpStream::connect(proxy)
            .map_err(|error| ProxyError::Connect(format!("{}:{}", proxy.0, proxy.1), error))?;
        match self.kind {
            ProxyKind::Socks5 => socks5_connect(&mut stream, &self.host, self.port)?,
            ProxyKind::Http => http_connect(&mut stream, &self.host, self.port)?,
        }
        Ok(stream)
    }
}

fn socks5_reply_text(code: u8) -> &'static str {
    match code {
        1 => "general failure",
        2 => "connection not allowed by the proxy's rules",
        3 => "network unreachable",
        4 => "host unreachable",
        5 => "connection refused",
        6 => "the connection timed out",
        7 => "command not supported",
        8 => "address type not supported",
        _ => "unknown error",
    }
}

/// A SOCKS5 CONNECT without authentication, the host sent by name so that the proxy resolves it.
fn socks5_connect(stream: &mut TcpStream, host: &str, port: u16) -> Result<(), ProxyError> {
    let name = host.as_bytes();
    let Ok(length) = u8::try_from(name.len()) else {
        return Err(ProxyError::Refused("the host name is too long".into()));
    };
    stream.write_all(&[5, 1, 0])?;
    let mut choice = [0u8; 2];
    stream.read_exact(&mut choice)?;
    if choice != [5, 0] {
        return Err(ProxyError::Refused("it asks for authentication".into()));
    }
    let mut request = vec![5, 1, 0, 3, length];
    request.extend_from_slice(name);
    request.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&request)?;
    let mut head = [0u8; 4];
    stream.read_exact(&mut head)?;
    if head[1] != 0 {
        return Err(ProxyError::Refused(socks5_reply_text(head[1]).into()));
    }
    // The address the proxy bound follows, then its port.
    let address = match head[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut length = [0u8; 1];
            stream.read_exact(&mut length)?;
            usize::from(length[0])
        }
        _ => return Err(ProxyError::Refused("its reply could not be read".into())),
    };
    let mut rest = vec![0u8; address + 2];
    stream.read_exact(&mut rest)?;
    Ok(())
}

/// An HTTP CONNECT. The reply's head is read a byte at a time, so that nothing of what the
/// host sends after it is taken.
fn http_connect(stream: &mut TcpStream, host: &str, port: u16) -> Result<(), ProxyError> {
    let target = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    stream.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n").as_bytes())?;
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 16 * 1024 {
            return Err(ProxyError::Refused("its reply is too long".into()));
        }
        stream.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    let status = head.lines().next().unwrap_or_default();
    let ok = status
        .split_whitespace()
        .nth(1)
        .is_some_and(|code| code.starts_with('2'));
    if !ok {
        return Err(ProxyError::Refused(status.to_string()));
    }
    Ok(())
}

/// Carries bytes between `stream` and the pair `input`/`output` until either side closes.
pub fn relay(
    stream: TcpStream,
    mut input: impl Read + Send + 'static,
    mut output: impl Write,
) -> io::Result<()> {
    let mut upstream = stream.try_clone()?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut input, &mut upstream);
        let _ = upstream.shutdown(Shutdown::Write);
    });
    let mut downstream = stream;
    io::copy(&mut downstream, &mut output)?;
    output.flush()
}

/// When the process was started as the proxy helper, does the helper's work and returns the
/// exit status; otherwise returns `None` at once.
pub fn run_if_proxy_helper(args: impl IntoIterator<Item = String>) -> Option<i32> {
    let args: Vec<String> = args.into_iter().skip(1).collect();
    if args.first().map(String::as_str) != Some(PROXY_SUBCOMMAND) {
        return None;
    }
    let result = ProxyRequest::parse(&args[1..])
        .and_then(|request| request.connect())
        .and_then(|stream| Ok(relay(stream, io::stdin(), io::stdout())?));
    Some(match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("zap-ng: {error}");
            1
        }
    })
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
