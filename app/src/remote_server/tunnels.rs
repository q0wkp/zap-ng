// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The daemon's side of tunnels (see the tunnel messages of `remote_server.proto`): for a
//! client, it runs `ssh` on this host through a ControlMaster socket that the user's own
//! `ssh` made here, and carries the command's standard input, output and error on the
//! client's connection.
//!
//! The `ssh` started here only joins that existing connection: it is given no password
//! prompt, no key and no forwarding, and when the socket has no live master behind it, it
//! fails instead of connecting anywhere (`BatchMode`, and a destination that names no
//! host). A tunnel belongs to the connection that opened it and is stopped with it.

use std::collections::HashMap;
use std::ffi::OsString;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use ::remote_server::client::tunnel::{MAX_CHUNK, WINDOW};
use ::remote_server::proto::{
    OpenTunnel, OpenTunnelResponse, OpenTunnelSuccess, ServerMessage, TunnelClosed, TunnelInput,
    TunnelOutput, TunnelPurpose, TunnelStream, TunnelWindow, open_tunnel_response, server_message,
};
use futures::future::{self, Either};
use futures::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use warpui::r#async::executor;

use super::server_model::ConnectionId;

/// The largest window a client may ask for: what one stream of one tunnel may hold in the
/// connection's queue.
const MAX_OUTPUT_WINDOW: u32 = 4 * WINDOW;

/// What the client sends for a command's standard input.
enum Input {
    Data(Vec<u8>),
    Eof,
}

/// The daemon's hold on one running tunnel. Dropping it stops the command.
struct Handle {
    input: async_channel::Sender<Input>,
    /// Bytes of input received and not yet written to the command.
    pending_input: Arc<AtomicUsize>,
    stdout_credit: async_channel::Sender<u32>,
    stderr_credit: async_channel::Sender<u32>,
    /// Closed when the handle is dropped, which the tunnel's task takes as the order to stop.
    _stop: async_channel::Sender<()>,
}

/// The tunnels of every connection.
pub(super) struct Tunnels {
    /// The program run for a tunnel: `ssh`, or its stand-in in a test.
    program: OsString,
    open: HashMap<(ConnectionId, u64), Handle>,
}

impl Default for Tunnels {
    fn default() -> Self {
        Self::with_program("ssh")
    }
}

/// The arguments `ssh` gets for a tunnel through the socket `control_path`.
pub(super) fn ssh_arguments(
    control_path: &str,
    purpose: TunnelPurpose,
    command: &str,
) -> Result<Vec<String>, String> {
    if !control_path.starts_with('/') || control_path.chars().any(char::is_control) {
        return Err(format!("{control_path:?} is no path of a socket"));
    }
    let mut arguments = Vec::new();
    if purpose == TunnelPurpose::StopMaster {
        arguments.extend(["-O".to_owned(), "exit".to_owned()]);
    }
    for option in [
        // Never ask for anything, and never open a connection of its own.
        "BatchMode=yes",
        "ControlMaster=no",
        "ForwardAgent=no",
        "ClearAllForwardings=yes",
    ] {
        arguments.extend(["-o".to_owned(), option.to_owned()]);
    }
    arguments.extend(::remote_server::ssh::ssh_args(std::path::Path::new(
        control_path,
    )));
    if purpose == TunnelPurpose::Command {
        if command.is_empty() {
            return Err("a tunnel needs a command".to_owned());
        }
        arguments.push(command.to_owned());
    }
    Ok(arguments)
}

impl Tunnels {
    pub(super) fn with_program(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            open: HashMap::new(),
        }
    }

    /// Starts the command of `request` for the connection `conn_id`, whose messages go out
    /// through `conn_tx`.
    pub(super) fn open(
        &mut self,
        conn_id: ConnectionId,
        request: OpenTunnel,
        conn_tx: async_channel::Sender<ServerMessage>,
        executor: &Arc<executor::Background>,
    ) -> OpenTunnelResponse {
        let result = match self.start(conn_id, request, conn_tx, executor) {
            Ok(()) => open_tunnel_response::Result::Success(OpenTunnelSuccess { window: WINDOW }),
            Err(error) => {
                log::warn!("Daemon: no tunnel for conn {conn_id}: {error}");
                open_tunnel_response::Result::Error(error)
            }
        };
        OpenTunnelResponse {
            result: Some(result),
        }
    }

    fn start(
        &mut self,
        conn_id: ConnectionId,
        request: OpenTunnel,
        conn_tx: async_channel::Sender<ServerMessage>,
        executor: &Arc<executor::Background>,
    ) -> Result<(), String> {
        let tunnel_id = request.tunnel_id;
        if self.open.contains_key(&(conn_id, tunnel_id)) {
            return Err(format!("tunnel {tunnel_id} is already open"));
        }
        let arguments = ssh_arguments(&request.control_path, request.purpose(), &request.command)?;
        let mut child = command::r#async::Command::new(&self.program)
            .args(&arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("ssh could not be started: {error}"))?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err("ssh was started without its streams".to_owned());
        };

        let window = request.window.clamp(1, MAX_OUTPUT_WINDOW) as usize;
        let (input_tx, input_rx) = async_channel::unbounded();
        let (stdout_credit_tx, stdout_credit_rx) = async_channel::unbounded();
        let (stderr_credit_tx, stderr_credit_rx) = async_channel::unbounded();
        let (stop_tx, stop_rx) = async_channel::bounded::<()>(1);
        let pending_input = Arc::new(AtomicUsize::new(0));
        self.open.insert(
            (conn_id, tunnel_id),
            Handle {
                input: input_tx,
                pending_input: Arc::clone(&pending_input),
                stdout_credit: stdout_credit_tx,
                stderr_credit: stderr_credit_tx,
                _stop: stop_tx,
            },
        );
        log::info!("Daemon: tunnel {tunnel_id} opened for conn {conn_id}");

        executor
            .spawn(async move {
                let run = async {
                    let outputs = future::join(
                        pump(
                            stdout,
                            tunnel_id,
                            TunnelStream::Stdout,
                            stdout_credit_rx,
                            window,
                            &conn_tx,
                        ),
                        pump(
                            stderr,
                            tunnel_id,
                            TunnelStream::Stderr,
                            stderr_credit_rx,
                            window,
                            &conn_tx,
                        ),
                    );
                    // The input may never end; the command's end does not wait for it.
                    let input = async {
                        feed(stdin, tunnel_id, input_rx, &pending_input, &conn_tx).await;
                        future::pending::<()>().await
                    };
                    future::select(Box::pin(outputs), Box::pin(input)).await;
                    child.status().await
                };
                let ended = match future::select(Box::pin(run), Box::pin(stop_rx.recv())).await {
                    Either::Left((status, _)) => Some(status),
                    Either::Right(_) => None,
                };
                match ended {
                    Some(status) => {
                        let exit_code = status.ok().and_then(|status| status.code());
                        log::info!("Daemon: tunnel {tunnel_id} ended with {exit_code:?}");
                        let _ = conn_tx.try_send(push(server_message::Message::TunnelClosed(
                            TunnelClosed {
                                tunnel_id,
                                exit_code,
                            },
                        )));
                    }
                    None => {
                        log::info!("Daemon: tunnel {tunnel_id} stopped");
                        let _ = child.kill();
                    }
                }
            })
            .detach();
        Ok(())
    }

    /// Bytes from the client for a command's standard input.
    pub(super) fn input(&mut self, conn_id: ConnectionId, input: TunnelInput) {
        let key = (conn_id, input.tunnel_id);
        let Some(handle) = self.open.get(&key) else {
            return;
        };
        let pending = handle
            .pending_input
            .fetch_add(input.data.len(), Ordering::AcqRel)
            + input.data.len();
        if pending > WINDOW as usize {
            // The client holds to the window it was given; one that does not is cut off
            // before its bytes pile up here.
            log::warn!(
                "Daemon: conn {conn_id} sent past the window of tunnel {}",
                input.tunnel_id
            );
            self.open.remove(&key);
            return;
        }
        if !input.data.is_empty() {
            let _ = handle.input.try_send(Input::Data(input.data));
        }
        if input.eof {
            let _ = handle.input.try_send(Input::Eof);
        }
    }

    /// The client took bytes of a stream out of its buffer.
    pub(super) fn window(&mut self, conn_id: ConnectionId, window: TunnelWindow) {
        let Some(handle) = self.open.get(&(conn_id, window.tunnel_id)) else {
            return;
        };
        let credit = match window.stream() {
            TunnelStream::Stdout => &handle.stdout_credit,
            TunnelStream::Stderr => &handle.stderr_credit,
            TunnelStream::Stdin => return,
        };
        let _ = credit.try_send(window.credit);
    }

    /// Stops a tunnel's command, if it still runs, and forgets the tunnel.
    pub(super) fn close(&mut self, conn_id: ConnectionId, tunnel_id: u64) {
        self.open.remove(&(conn_id, tunnel_id));
    }

    /// The connection is gone, and its tunnels with it.
    pub(super) fn close_connection(&mut self, conn_id: ConnectionId) {
        self.open.retain(|(owner, _), _| *owner != conn_id);
    }

    #[cfg(test)]
    pub(super) fn open_count(&self) -> usize {
        self.open.len()
    }
}

fn push(message: server_message::Message) -> ServerMessage {
    ServerMessage {
        request_id: String::new(),
        message: Some(message),
    }
}

/// Sends what the command writes to `reader`, never more than the client has room for.
async fn pump(
    mut reader: impl AsyncRead + Unpin,
    tunnel_id: u64,
    stream: TunnelStream,
    credits: async_channel::Receiver<u32>,
    window: usize,
    conn_tx: &async_channel::Sender<ServerMessage>,
) {
    let output = |data: Vec<u8>, eof: bool| {
        push(server_message::Message::TunnelOutput(TunnelOutput {
            tunnel_id,
            stream: stream.into(),
            data,
            eof,
        }))
    };
    let mut credit = window;
    let mut buffer = vec![0; MAX_CHUNK];
    loop {
        while let Ok(more) = credits.try_recv() {
            credit = credit.saturating_add(more as usize);
        }
        if credit == 0 {
            match credits.recv().await {
                Ok(more) => credit = more as usize,
                // The tunnel was closed.
                Err(_) => return,
            }
            continue;
        }
        let limit = credit.min(MAX_CHUNK);
        match reader.read(&mut buffer[..limit]).await {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                credit -= count;
                if conn_tx
                    .try_send(output(buffer[..count].to_vec(), false))
                    .is_err()
                {
                    return;
                }
            }
        }
    }
    let _ = conn_tx.try_send(output(Vec::new(), true));
}

/// Writes the client's bytes to the command's standard input, telling the client of each
/// piece written so that it may send as much again.
async fn feed(
    mut stdin: impl AsyncWrite + Unpin,
    tunnel_id: u64,
    input: async_channel::Receiver<Input>,
    pending_input: &AtomicUsize,
    conn_tx: &async_channel::Sender<ServerMessage>,
) {
    while let Ok(Input::Data(data)) = input.recv().await {
        if stdin.write_all(&data).await.is_err() || stdin.flush().await.is_err() {
            break;
        }
        pending_input.fetch_sub(data.len(), Ordering::AcqRel);
        let _ = conn_tx.try_send(push(server_message::Message::TunnelWindow(TunnelWindow {
            tunnel_id,
            stream: TunnelStream::Stdin.into(),
            credit: data.len() as u32,
        })));
    }
    // Dropping `stdin` closes the command's standard input.
}

#[cfg(test)]
#[path = "tunnels_tests.rs"]
mod tests;
