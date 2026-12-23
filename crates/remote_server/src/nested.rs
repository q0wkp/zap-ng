// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Hosts reached by an `ssh` typed inside an SSH session: local > bastion > staging.
//!
//! The ControlMaster socket of such a connection lies on the host the `ssh` ran on (the
//! parent), not on this machine, so nothing here can start `ssh` against it. What the
//! first hop does with a local `ssh -o ControlPath=<socket> ...` is done for a further
//! hop through a tunnel of the parent's SSH extension ([`crate::client::tunnel`]), which
//! runs that same `ssh` on the parent.
//!
//! Such a socket is named on this machine by a path that cannot exist,
//! `/zap-ng-nested/<parent session>/<path on the parent>` ([`local_path`]), so that the
//! code written for a local socket path carries it unchanged; the functions of
//! [`crate::ssh`] look the path up here ([`route_for`]) before they start a local `ssh`.

use std::collections::HashMap;
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Output};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use futures::io::AsyncRead;
use warp_core::SessionId;
use warpui_core::r#async::FutureExt as _;

use crate::client::RemoteServerClient;
use crate::client::tunnel::{Tunnel, TunnelExit};
use crate::proto::TunnelPurpose;
use crate::ssh::SshCommandError;

/// What the path of a parent's socket starts with on this machine.
const PREFIX: &str = "/zap-ng-nested/";

/// The exit code OpenSSH itself gives for a connection it lost; a tunnel whose own
/// connection was lost reports the same.
pub const CONNECTION_LOST_EXIT_CODE: i32 = 255;

/// How long a command of the session's own (a generator's, a completion's) may run on a
/// further host before it is given up.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

/// The name on this machine of the socket `control_path` on the host of `parent`.
pub fn local_path(parent: SessionId, control_path: &str) -> PathBuf {
    PathBuf::from(format!("{PREFIX}{}{control_path}", parent.as_u64()))
}

/// The session whose host the socket named `path` lies on, and its path there. `None` for
/// the path of a socket on this machine.
pub fn parse(path: &Path) -> Option<(SessionId, String)> {
    let rest = path.to_str()?.strip_prefix(PREFIX)?;
    let slash = rest.find('/')?;
    let parent = rest[..slash].parse::<u64>().ok()?;
    Some((SessionId::from(parent), rest[slash..].to_owned()))
}

/// Whether `path` names a socket on another host.
pub fn is_nested(path: &Path) -> bool {
    parse(path).is_some()
}

/// The way to one parent's socket.
pub struct Route {
    parent: SessionId,
    control_path: String,
}

/// The client connected to the SSH extension of each session's host, for the sessions the
/// application told of ([`set_parent_client`]).
static PARENT_CLIENTS: LazyLock<Mutex<HashMap<SessionId, Arc<RemoteServerClient>>>> =
    LazyLock::new(Default::default);

fn parent_clients() -> std::sync::MutexGuard<'static, HashMap<SessionId, Arc<RemoteServerClient>>> {
    PARENT_CLIENTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The route for the socket named `path`. `None` for the path of a socket on this machine.
pub fn route_for(path: &Path) -> Option<Route> {
    let (parent, control_path) = parse(path)?;
    Some(Route {
        parent,
        control_path,
    })
}

/// Records the client now connected to the SSH extension of the host of `parent`, or that
/// there is none any more. Routes through `parent` use it from then on.
pub fn set_parent_client(parent: SessionId, client: Option<Arc<RemoteServerClient>>) {
    match client {
        Some(client) => parent_clients().insert(parent, client),
        None => parent_clients().remove(&parent),
    };
}

/// A session on a host reached through another session's host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hop {
    /// The session of the shell the `ssh` was typed in.
    pub parent: SessionId,
    /// The hosts on the way, from the first one reached from this machine to this
    /// session's own.
    pub path: Vec<String>,
    /// Whether the session lost its SSH extension because the connection it goes through
    /// was lost, and waits for that one to come back.
    pub blocked: bool,
}

static HOPS: LazyLock<Mutex<HashMap<SessionId, Hop>>> = LazyLock::new(Default::default);

fn hops() -> std::sync::MutexGuard<'static, HashMap<SessionId, Hop>> {
    HOPS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Records that `session` is reached through `parent`, along `path`.
pub fn record_hop(session: SessionId, parent: SessionId, path: Vec<String>) {
    hops().insert(
        session,
        Hop {
            parent,
            path,
            blocked: false,
        },
    );
}

/// What was recorded of `session`, if it is reached through another session's host.
pub fn hop(session: SessionId) -> Option<Hop> {
    hops().get(&session).cloned()
}

/// Marks `session` as waiting for the connection it goes through, or as no longer waiting.
pub fn set_hop_blocked(session: SessionId, blocked: bool) {
    if let Some(hop) = hops().get_mut(&session) {
        hop.blocked = blocked;
    }
}

/// Forgets `session`, and the client of its parent once no other session goes through it.
pub fn forget_hop(session: SessionId) {
    let mut hops = hops();
    let Some(hop) = hops.remove(&session) else {
        return;
    };
    if !hops.values().any(|other| other.parent == hop.parent) {
        parent_clients().remove(&hop.parent);
    }
}

impl Route {
    /// The session whose host the socket lies on.
    pub fn parent(&self) -> SessionId {
        self.parent
    }

    /// The parent's client, when it is connected and its server has tunnels.
    pub fn client(&self) -> Option<Arc<RemoteServerClient>> {
        parent_clients()
            .get(&self.parent)
            .cloned()
            .filter(|client| !client.is_disconnected() && client.supports_tunnels())
    }

    /// Starts `command` on the host behind the socket.
    pub async fn open(&self, command: &str) -> std::io::Result<Tunnel> {
        self.open_for(TunnelPurpose::Command, command).await
    }

    async fn open_for(&self, purpose: TunnelPurpose, command: &str) -> std::io::Result<Tunnel> {
        let client = self.client().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "the SSH extension of the host this connection goes through is not connected",
            )
        })?;
        client
            .open_tunnel(&self.control_path, purpose, command)
            .await
            .map_err(std::io::Error::other)
    }

    /// Starts `command`, a server's proxy, on the host behind the socket and connects a
    /// client to it, as [`RemoteServerClient::from_child_streams`] does with a local `ssh`.
    pub async fn connect(
        &self,
        command: &str,
        executor: &warpui_core::r#async::executor::Background,
    ) -> std::io::Result<crate::transport::Connection> {
        let Tunnel {
            stdin,
            stdout,
            stderr,
            process,
        } = self.open(command).await?;
        crate::client::spawn_stderr_forwarder(stderr, executor);
        let (client, event_rx, failure_rx, host_response_rx) =
            RemoteServerClient::new(stdout, stdin, executor);
        Ok(crate::transport::Connection {
            client,
            event_rx,
            failure_rx,
            host_response_rx,
            child: crate::transport::ConnectionProcess::Tunnel(process),
            control_path: crate::transport::ControlPath::None,
        })
    }

    /// Runs `command` on the host behind the socket with `input` as its standard input,
    /// as a local `ssh` through a local socket would.
    pub async fn run(
        &self,
        command: &str,
        input: impl AsyncRead + Unpin,
        timeout: Duration,
    ) -> Result<Output, SshCommandError> {
        let tunnel = self
            .open(command)
            .await
            .map_err(SshCommandError::SpawnFailed)?;
        let outcome = tunnel
            .run(input)
            .with_timeout(timeout)
            .await
            .map_err(|_| SshCommandError::TimedOut { timeout })?;
        Ok(Output {
            status: exit_status(outcome.exit),
            stdout: outcome.stdout,
            stderr: outcome.stderr,
        })
    }

    /// Asks the ControlMaster behind the socket to exit, as `ssh -O exit` does.
    pub async fn stop_master(&self, timeout: Duration) {
        match self.open_for(TunnelPurpose::StopMaster, "").await {
            Ok(tunnel) => {
                let _ = tunnel.run(futures::io::empty()).with_timeout(timeout).await;
            }
            Err(error) => {
                log::info!("The ControlMaster on the parent host was not stopped: {error}")
            }
        }
    }
}

/// `exit` as the status of a local `ssh` that ended the same way.
pub fn exit_status(exit: TunnelExit) -> ExitStatus {
    match exit {
        TunnelExit::Exited(Some(code)) => ExitStatus::from_raw((code & 0xff) << 8),
        // Ended by a signal: which one is not told.
        TunnelExit::Exited(None) => ExitStatus::from_raw(libc_sigkill()),
        TunnelExit::Lost => ExitStatus::from_raw(CONNECTION_LOST_EXIT_CODE << 8),
    }
}

/// SIGKILL's number, the same on Linux and macOS.
const fn libc_sigkill() -> i32 {
    9
}

#[cfg(test)]
#[path = "nested_tests.rs"]
mod tests;
