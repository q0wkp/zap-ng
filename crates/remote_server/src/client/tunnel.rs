// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The client's side of tunnels: byte streams to a command on a further host, which the
//! server at the other end of this client's connection reaches through an OpenSSH
//! connection made on its host (see the tunnel messages of `remote_server.proto`).
//!
//! A [`Tunnel`] is the command's standard input, output and error with the process behind
//! them. Its messages travel on the client's own connection, so it ends when that
//! connection does. Each stream has a window: [`TunnelReader`] grants the server more as
//! its bytes are taken out, and [`TunnelWriter`] waits for the server's grant before it
//! sends more.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};

use dashmap::DashMap;
use futures::Stream as _;
use futures::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

use super::{ClientError, RemoteServerClient};
use crate::proto::{
    ClientMessage, CloseTunnel, ErrorCode, OpenTunnel, ServerMessage, TunnelInput, TunnelPurpose,
    TunnelStream, TunnelWindow, notification, open_tunnel_response, server_message,
    session_scoped_request,
};
use crate::protocol::RequestId;

/// The capability a server names in its `InitializeResponse` when it knows the tunnel
/// messages.
pub const CAPABILITY: &str = "tunnel";

/// How many bytes of one stream may be on their way or waiting to be taken out.
pub const WINDOW: u32 = 256 * 1024;

/// The most bytes one message carries.
pub const MAX_CHUNK: usize = 32 * 1024;

/// A reader grants the sender more once this many bytes were taken out.
const GRANT_THRESHOLD: u32 = WINDOW / 4;

/// How the command behind a tunnel ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelExit {
    /// It exited with this code, or was ended by a signal.
    Exited(Option<i32>),
    /// The connection that carried the tunnel was lost before the command ended.
    Lost,
}

/// Where the reader task puts what the server sends for one tunnel.
struct Inbox {
    stdout: Option<async_channel::Sender<Vec<u8>>>,
    stderr: Option<async_channel::Sender<Vec<u8>>>,
    stdin_credit: async_channel::Sender<u32>,
    closed: async_channel::Sender<Option<i32>>,
}

/// The tunnels open on one client.
#[derive(Default)]
pub(super) struct TunnelTable {
    next_id: AtomicU64,
    inboxes: DashMap<u64, Inbox>,
}

impl TunnelTable {
    /// Takes `msg` when it belongs to a tunnel; any other message is handed back.
    pub(super) fn take_push(&self, msg: ServerMessage) -> Option<ServerMessage> {
        match &msg.message {
            Some(server_message::Message::TunnelOutput(output)) => {
                if let Some(mut inbox) = self.inboxes.get_mut(&output.tunnel_id) {
                    let sender = match output.stream() {
                        TunnelStream::Stderr => &mut inbox.stderr,
                        _ => &mut inbox.stdout,
                    };
                    if !output.data.is_empty()
                        && let Some(sender) = sender
                    {
                        let _ = sender.try_send(output.data.clone());
                    }
                    if output.eof {
                        *sender = None;
                    }
                }
                None
            }
            Some(server_message::Message::TunnelWindow(window)) => {
                if let Some(inbox) = self.inboxes.get(&window.tunnel_id) {
                    let _ = inbox.stdin_credit.try_send(window.credit);
                }
                None
            }
            Some(server_message::Message::TunnelClosed(closed)) => {
                // Dropping the inbox ends the streams once their buffers are read.
                if let Some((_, inbox)) = self.inboxes.remove(&closed.tunnel_id) {
                    let _ = inbox.closed.try_send(closed.exit_code);
                }
                None
            }
            _ => Some(msg),
        }
    }

    /// The connection is gone: every tunnel ends as [`TunnelExit::Lost`].
    pub(super) fn close_all(&self) {
        self.inboxes.clear();
    }
}

/// A command on a further host, as its three streams and its process.
pub struct Tunnel {
    pub stdin: TunnelWriter,
    pub stdout: TunnelReader,
    pub stderr: TunnelReader,
    pub process: TunnelProcess,
}

/// What a command run to its end through a tunnel left.
#[derive(Debug)]
pub struct TunnelOutcome {
    pub exit: TunnelExit,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Tunnel {
    /// Feeds `input` to the command, closes its standard input and collects what it writes
    /// until it ends.
    pub async fn run(self, input: impl AsyncRead + Unpin) -> TunnelOutcome {
        let Tunnel {
            mut stdin,
            mut stdout,
            mut stderr,
            mut process,
        } = self;
        let feed = async move {
            let _ = futures::io::copy(input, &mut stdin).await;
            let _ = stdin.close().await;
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let _ = futures::join!(
            feed,
            stdout.read_to_end(&mut out),
            stderr.read_to_end(&mut err)
        );
        TunnelOutcome {
            exit: process.status().await,
            stdout: out,
            stderr: err,
        }
    }
}

/// One of a tunnel's output streams. Reading to the end returns everything the command
/// wrote to it.
pub struct TunnelReader {
    tunnel_id: u64,
    stream: TunnelStream,
    chunks: Pin<Box<async_channel::Receiver<Vec<u8>>>>,
    chunk: Vec<u8>,
    position: usize,
    /// Bytes taken out and not yet granted back to the server.
    ungranted: u32,
    outbound: async_channel::Sender<ClientMessage>,
}

impl AsyncRead for TunnelReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<std::io::Result<usize>> {
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let me = &mut *self;
        loop {
            if me.position < me.chunk.len() {
                let count = buf.len().min(me.chunk.len() - me.position);
                buf[..count].copy_from_slice(&me.chunk[me.position..me.position + count]);
                me.position += count;
                me.ungranted += count as u32;
                if me.ungranted >= GRANT_THRESHOLD {
                    let _ = me.outbound.try_send(ClientMessage::notification(
                        notification::Message::TunnelWindow(TunnelWindow {
                            tunnel_id: me.tunnel_id,
                            stream: me.stream.into(),
                            credit: me.ungranted,
                        }),
                    ));
                    me.ungranted = 0;
                }
                return Poll::Ready(Ok(count));
            }
            match me.chunks.as_mut().poll_next(cx) {
                Poll::Ready(Some(chunk)) => {
                    me.chunk = chunk;
                    me.position = 0;
                }
                Poll::Ready(None) => return Poll::Ready(Ok(0)),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

/// A tunnel's standard input. Closing or dropping it closes the command's.
pub struct TunnelWriter {
    tunnel_id: u64,
    /// Bytes the server lets us send now.
    credit: u32,
    credits: Pin<Box<async_channel::Receiver<u32>>>,
    outbound: async_channel::Sender<ClientMessage>,
    closed: bool,
}

impl TunnelWriter {
    fn send(&self, data: Vec<u8>, eof: bool) -> std::io::Result<()> {
        self.outbound
            .try_send(ClientMessage::notification(
                notification::Message::TunnelInput(TunnelInput {
                    tunnel_id: self.tunnel_id,
                    data,
                    eof,
                }),
            ))
            .map_err(|_| std::io::ErrorKind::BrokenPipe.into())
    }

    fn send_eof(&mut self) {
        if !self.closed {
            self.closed = true;
            let _ = self.send(Vec::new(), true);
        }
    }
}

impl AsyncWrite for TunnelWriter {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.closed {
            return Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let me = &mut *self;
        while me.credit == 0 {
            match me.credits.as_mut().poll_next(cx) {
                Poll::Ready(Some(credit)) => me.credit = me.credit.saturating_add(credit),
                // The tunnel is closed or its connection lost.
                Poll::Ready(None) => {
                    return Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
                }
                Poll::Pending => return Poll::Pending,
            }
        }
        let count = buf.len().min(me.credit as usize).min(MAX_CHUNK);
        me.send(buf[..count].to_vec(), false)?;
        me.credit -= count as u32;
        Poll::Ready(Ok(count))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_close(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.send_eof();
        Poll::Ready(Ok(()))
    }
}

impl Drop for TunnelWriter {
    fn drop(&mut self) {
        self.send_eof();
    }
}

/// The command behind a tunnel. Dropping it stops the command.
pub struct TunnelProcess {
    tunnel_id: u64,
    table: Arc<TunnelTable>,
    outbound: async_channel::Sender<ClientMessage>,
    closed: async_channel::Receiver<Option<i32>>,
    exit: Option<TunnelExit>,
}

impl std::fmt::Debug for TunnelProcess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TunnelProcess")
            .field("tunnel_id", &self.tunnel_id)
            .field("exit", &self.exit)
            .finish_non_exhaustive()
    }
}

impl TunnelProcess {
    /// How the command ended, if it has.
    pub fn try_status(&mut self) -> Option<TunnelExit> {
        if self.exit.is_none() {
            self.exit = match self.closed.try_recv() {
                Ok(code) => Some(TunnelExit::Exited(code)),
                Err(async_channel::TryRecvError::Closed) => Some(TunnelExit::Lost),
                Err(async_channel::TryRecvError::Empty) => None,
            };
        }
        self.exit
    }

    /// Waits for the command to end.
    pub async fn status(&mut self) -> TunnelExit {
        if let Some(exit) = self.exit {
            return exit;
        }
        let exit = match self.closed.recv().await {
            Ok(code) => TunnelExit::Exited(code),
            Err(_) => TunnelExit::Lost,
        };
        self.exit = Some(exit);
        exit
    }
}

impl Drop for TunnelProcess {
    fn drop(&mut self) {
        self.table.inboxes.remove(&self.tunnel_id);
        let _ = self.outbound.try_send(ClientMessage::notification(
            notification::Message::CloseTunnel(CloseTunnel {
                tunnel_id: self.tunnel_id,
            }),
        ));
    }
}

impl RemoteServerClient {
    /// Whether the server at the other end knows the tunnel messages. Known once the
    /// initialize handshake is done.
    pub fn supports_tunnels(&self) -> bool {
        self.tunnel_capable.load(Ordering::Acquire)
    }

    /// Has the server run `command` on the host behind the ControlMaster socket
    /// `control_path` of its own host (or, with [`TunnelPurpose::StopMaster`], ask that
    /// master to exit), and returns the streams to it.
    pub async fn open_tunnel(
        &self,
        control_path: &str,
        purpose: TunnelPurpose,
        command: &str,
    ) -> Result<Tunnel, ClientError> {
        if !self.supports_tunnels() {
            return Err(ClientError::ServerError {
                code: ErrorCode::InvalidRequest,
                message: "the SSH extension on the host has no tunnels".to_owned(),
            });
        }
        let tunnel_id = self.tunnels.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (stdout_tx, stdout_rx) = async_channel::unbounded();
        let (stderr_tx, stderr_rx) = async_channel::unbounded();
        let (credit_tx, credit_rx) = async_channel::unbounded();
        let (closed_tx, closed_rx) = async_channel::bounded(1);
        // Before the request goes out: the command's output may follow the response at once.
        self.tunnels.inboxes.insert(
            tunnel_id,
            Inbox {
                stdout: Some(stdout_tx),
                stderr: Some(stderr_tx),
                stdin_credit: credit_tx,
                closed: closed_tx,
            },
        );
        // From here on, dropping the process forgets the tunnel on both sides.
        let process = TunnelProcess {
            tunnel_id,
            table: Arc::clone(&self.tunnels),
            outbound: self.outbound_tx.clone(),
            closed: closed_rx,
            exit: None,
        };

        let request_id = RequestId::new();
        let msg = ClientMessage::session_scoped(
            request_id.to_string(),
            session_scoped_request::Message::OpenTunnel(OpenTunnel {
                tunnel_id,
                control_path: control_path.to_owned(),
                purpose: purpose.into(),
                command: command.to_owned(),
                window: WINDOW,
            }),
        );
        let response = self.send_request_internal(request_id, msg).await?;
        let window = match response.message {
            Some(server_message::Message::OpenTunnelResponse(response)) => match response.result {
                Some(open_tunnel_response::Result::Success(success)) => success.window,
                Some(open_tunnel_response::Result::Error(message)) => {
                    return Err(ClientError::ServerError {
                        code: ErrorCode::Internal,
                        message,
                    });
                }
                None => return Err(ClientError::UnexpectedResponse),
            },
            _ => return Err(ClientError::UnexpectedResponse),
        };

        let reader = |stream, chunks| TunnelReader {
            tunnel_id,
            stream,
            chunks: Box::pin(chunks),
            chunk: Vec::new(),
            position: 0,
            ungranted: 0,
            outbound: self.outbound_tx.clone(),
        };
        Ok(Tunnel {
            stdin: TunnelWriter {
                tunnel_id,
                credit: window,
                credits: Box::pin(credit_rx),
                outbound: self.outbound_tx.clone(),
                closed: false,
            },
            stdout: reader(TunnelStream::Stdout, stdout_rx),
            stderr: reader(TunnelStream::Stderr, stderr_rx),
            process,
        })
    }
}

#[cfg(test)]
#[path = "../tunnel_tests.rs"]
mod tests;
