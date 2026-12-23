// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use tokio::io::{DuplexStream, ReadHalf, WriteHalf};
use tokio_util::compat::{Compat, TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};
use warpui_core::r#async::executor;

use super::*;
use crate::client::InitializeParams;
use crate::proto::{
    InitializeResponse, OpenTunnelResponse, OpenTunnelSuccess, TunnelClosed, TunnelOutput,
    client_message,
};
use crate::protocol;

/// The server's end of a client's connection, driven by the test.
struct Server {
    reader: Compat<ReadHalf<DuplexStream>>,
    writer: Compat<WriteHalf<DuplexStream>>,
}

impl Server {
    async fn next(&mut self) -> ClientMessage {
        protocol::read_client_message(&mut self.reader)
            .await
            .expect("the client sent a message")
    }

    async fn next_notification(&mut self) -> notification::Message {
        match self.next().await.message {
            Some(client_message::Message::Notification(wrapper)) => wrapper.message.unwrap(),
            other => panic!("expected a notification, got {other:?}"),
        }
    }

    async fn send(&mut self, request_id: &str, message: server_message::Message) {
        protocol::write_server_message(
            &mut self.writer,
            &ServerMessage {
                request_id: request_id.to_owned(),
                message: Some(message),
            },
        )
        .await
        .unwrap();
        self.writer.flush().await.unwrap();
    }

    async fn output(&mut self, tunnel_id: u64, stream: TunnelStream, data: &[u8], eof: bool) {
        self.send(
            "",
            server_message::Message::TunnelOutput(TunnelOutput {
                tunnel_id,
                stream: stream.into(),
                data: data.to_vec(),
                eof,
            }),
        )
        .await;
    }

    /// Answers the client's `OpenTunnel` with a window of `window` bytes for its input.
    async fn accept_tunnel(&mut self, window: u32) -> OpenTunnel {
        let msg = self.next().await;
        let open = match msg.message {
            Some(client_message::Message::SessionScoped(wrapper)) => match wrapper.message {
                Some(session_scoped_request::Message::OpenTunnel(open)) => open,
                other => panic!("expected OpenTunnel, got {other:?}"),
            },
            other => panic!("expected a request, got {other:?}"),
        };
        self.send(
            &msg.request_id,
            server_message::Message::OpenTunnelResponse(OpenTunnelResponse {
                result: Some(open_tunnel_response::Result::Success(OpenTunnelSuccess {
                    window,
                })),
            }),
        )
        .await;
        open
    }
}

/// A client whose server named `capabilities` in the initialize handshake.
async fn connected(capabilities: &[&str]) -> (RemoteServerClient, Server, executor::Background) {
    let (client_stream, server_stream) = tokio::io::duplex(4 * 1024 * 1024);
    let (server_read, server_write) = tokio::io::split(server_stream);
    let (client_read, client_write) = tokio::io::split(client_stream);
    let executor = executor::Background::default();
    let (client, _events, _failures, _host_responses) =
        RemoteServerClient::new(client_read.compat(), client_write.compat_write(), &executor);
    let mut server = Server {
        reader: server_read.compat(),
        writer: server_write.compat_write(),
    };
    let capabilities = capabilities.iter().map(|c| (*c).to_owned()).collect();
    let (initialized, ()) = tokio::join!(
        client.initialize(
            None,
            InitializeParams {
                crash_reporting_enabled: false,
            }
        ),
        async {
            let msg = server.next().await;
            server
                .send(
                    &msg.request_id,
                    server_message::Message::InitializeResponse(InitializeResponse {
                        server_version: "test".to_owned(),
                        host_id: "host".to_owned(),
                        capabilities,
                    }),
                )
                .await;
        }
    );
    initialized.unwrap();
    (client, server, executor)
}

/// Runs a test's body, failing it when it has not ended in time: a tunnel that stops
/// moving bytes leaves its ends waiting for good, and a test must fail then, not hang.
async fn within(test: impl std::future::Future<Output = ()>) {
    tokio::time::timeout(std::time::Duration::from_secs(30), test)
        .await
        .expect("the test ended in time");
}

#[tokio::test]
async fn a_server_without_the_capability_is_not_asked_for_a_tunnel() {
    within(async {
        let (client, _server, _executor) = connected(&[]).await;
        assert!(!client.supports_tunnels());

        let result = client
            .open_tunnel("/home/u/.ssh/1", TunnelPurpose::Command, "true")
            .await;

        // Refused here, without a request the server would not understand: nothing was sent.
        assert!(matches!(result, Err(ClientError::ServerError { .. })));
        assert!(client.outbound_tx.is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_tunnel_carries_bytes_both_ways_and_reports_the_exit_code() {
    within(async {
        let (client, mut server, _executor) = connected(&[CAPABILITY]).await;
        assert!(client.supports_tunnels());

        let (tunnel, open) = tokio::join!(
            client.open_tunnel("/home/u/.ssh/7", TunnelPurpose::Command, "cat"),
            server.accept_tunnel(WINDOW)
        );
        let tunnel = tunnel.unwrap();
        assert_eq!(open.control_path, "/home/u/.ssh/7");
        assert_eq!(open.command, "cat");
        assert_eq!(open.purpose(), TunnelPurpose::Command);
        assert_eq!(open.window, WINDOW);
        let tunnel_id = open.tunnel_id;

        let serve = async {
            // What comes in goes back out, as `cat` does, until the input ends.
            loop {
                match server.next_notification().await {
                    notification::Message::TunnelInput(input) => {
                        assert_eq!(input.tunnel_id, tunnel_id);
                        server
                            .output(tunnel_id, TunnelStream::Stdout, &input.data, false)
                            .await;
                        if input.eof {
                            break;
                        }
                    }
                    other => panic!("unexpected {other:?}"),
                }
            }
            server
                .output(tunnel_id, TunnelStream::Stderr, b"warning\n", true)
                .await;
            server
                .output(tunnel_id, TunnelStream::Stdout, b"", true)
                .await;
            server
                .send(
                    "",
                    server_message::Message::TunnelClosed(TunnelClosed {
                        tunnel_id,
                        exit_code: Some(3),
                    }),
                )
                .await;
        };
        let (outcome, ()) = tokio::join!(tunnel.run(&b"hello over two hops"[..]), serve);

        assert_eq!(outcome.stdout, b"hello over two hops");
        assert_eq!(outcome.stderr, b"warning\n");
        assert_eq!(outcome.exit, TunnelExit::Exited(Some(3)));
    })
    .await;
}

#[tokio::test]
async fn the_writer_sends_no_more_than_the_server_granted() {
    within(async {
        let (client, mut server, _executor) = connected(&[CAPABILITY]).await;
        let (tunnel, open) = tokio::join!(
            client.open_tunnel("/s", TunnelPurpose::Command, "cat"),
            server.accept_tunnel(4)
        );
        let mut tunnel = tunnel.unwrap();
        let tunnel_id = open.tunnel_id;

        let write = async {
            tunnel.stdin.write_all(b"0123456789").await.unwrap();
            tunnel.stdin.close().await.unwrap();
        };
        let serve = async {
            // The window is 4 bytes: that much comes, and nothing more until more is granted.
            let notification::Message::TunnelInput(first) = server.next_notification().await else {
                panic!("expected input");
            };
            assert_eq!(first.data, b"0123");
            let more =
                tokio::time::timeout(std::time::Duration::from_millis(200), server.next()).await;
            assert!(more.is_err(), "the client sent past its window: {more:?}");

            server
                .send(
                    "",
                    server_message::Message::TunnelWindow(TunnelWindow {
                        tunnel_id,
                        stream: TunnelStream::Stdin.into(),
                        credit: 100,
                    }),
                )
                .await;
            let notification::Message::TunnelInput(rest) = server.next_notification().await else {
                panic!("expected input");
            };
            assert_eq!(rest.data, b"456789");
            let notification::Message::TunnelInput(end) = server.next_notification().await else {
                panic!("expected the end of input");
            };
            assert!(end.eof);
        };
        tokio::join!(write, serve);
    })
    .await;
}

#[tokio::test]
async fn the_reader_grants_the_server_more_as_bytes_are_taken_out() {
    within(async {
        let (client, mut server, _executor) = connected(&[CAPABILITY]).await;
        let (tunnel, open) = tokio::join!(
            client.open_tunnel("/s", TunnelPurpose::Command, "yes"),
            server.accept_tunnel(WINDOW)
        );
        let mut tunnel = tunnel.unwrap();
        let tunnel_id = open.tunnel_id;

        let sent = vec![b'y'; GRANT_THRESHOLD as usize];
        for chunk in sent.chunks(MAX_CHUNK) {
            server
                .output(tunnel_id, TunnelStream::Stdout, chunk, false)
                .await;
        }
        let mut received = vec![0; sent.len()];
        tunnel.stdout.read_exact(&mut received).await.unwrap();
        assert_eq!(received, sent);

        match server.next_notification().await {
            notification::Message::TunnelWindow(window) => {
                assert_eq!(window.tunnel_id, tunnel_id);
                assert_eq!(window.stream(), TunnelStream::Stdout);
                assert_eq!(window.credit, GRANT_THRESHOLD);
            }
            other => panic!("expected a window grant, got {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn a_tunnel_ends_as_lost_with_its_connection() {
    within(async {
        let (client, mut server, _executor) = connected(&[CAPABILITY]).await;
        let (tunnel, _open) = tokio::join!(
            client.open_tunnel("/s", TunnelPurpose::Command, "sleep 100"),
            server.accept_tunnel(WINDOW)
        );
        let mut tunnel = tunnel.unwrap();
        assert_eq!(tunnel.process.try_status(), None);

        drop(server);

        assert_eq!(tunnel.process.status().await, TunnelExit::Lost);
        let mut rest = Vec::new();
        tunnel.stdout.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty());
    })
    .await;
}

#[tokio::test]
async fn dropping_the_process_closes_the_tunnel_on_the_server() {
    within(async {
        let (client, mut server, _executor) = connected(&[CAPABILITY]).await;
        let (tunnel, open) = tokio::join!(
            client.open_tunnel("/s", TunnelPurpose::Command, "sleep 100"),
            server.accept_tunnel(WINDOW)
        );
        drop(tunnel.unwrap());

        // The input's end, then the close.
        let mut closed = false;
        for _ in 0..2 {
            if let notification::Message::CloseTunnel(close) = server.next_notification().await {
                assert_eq!(close.tunnel_id, open.tunnel_id);
                closed = true;
            }
        }
        assert!(closed);
    })
    .await;
}
