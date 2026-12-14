// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The remote server for a shell of another user than the one who logged in (`sudo -s`,
//! `su`). The SSH connection reaches the host as the login user, while the daemon that
//! serves such a shell has to run as the shell's user, to see the files and run the
//! commands that user may. Two processes meet at a socket:
//!
//! - `remote-server-relay`, started over SSH as the login user, listens on a socket in a
//!   directory of its own under `/tmp` and carries stdin/stdout to the one connection it
//!   accepts, which must come from the shell's user (the kernel says who connects);
//! - `remote-server-proxy --via <socket>`, started from the shell itself and so as its
//!   user, connects to that socket and to its own user's daemon, starting the daemon as
//!   a proxy over SSH does.
//!
//! The socket's directory is created by the relay and writable by its user alone, so the
//! proxy connects to the relay and to nothing else; its name is long and random, and the
//! directory cannot be listed by others.

use std::ffi::{CStr, CString};
use std::fs::Permissions;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::Duration;

use super::proxy;

/// How long the relay waits for the proxy, and the proxy for the relay's socket.
const MEET_TIMEOUT: Duration = Duration::from_secs(20);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The variables that point into a user's own directories. A shell entered with `sudo -s`
/// or `su` may keep those of the user it came from.
const USER_DIRECTORY_VARIABLES: [&str; 5] = [
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
    "XDG_RUNTIME_DIR",
];

/// Entry point for `remote-server-relay`.
pub fn run(socket: &Path, peer_user: &str) -> anyhow::Result<()> {
    let peer_uid = uid_of_user(peer_user)
        .ok_or_else(|| anyhow::anyhow!("relay: the host has no user {peer_user}"))?;
    let directory = socket
        .parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!("relay: the socket needs a directory of its own"))?;

    // The directory must be new: an existing one may belong to someone else.
    std::fs::DirBuilder::new().mode(0o711).create(directory)?;
    let cleanup = RemoveOnDrop {
        socket: socket.to_owned(),
        directory: directory.to_owned(),
    };
    // Whatever the umask is: others may pass through, and not list.
    std::fs::set_permissions(directory, Permissions::from_mode(0o711))?;

    let listener = UnixListener::bind(socket)?;
    std::fs::set_permissions(socket, Permissions::from_mode(0o666))?;
    listener.set_nonblocking(true)?;
    log::info!("Relay: waiting for the proxy of {peer_user}");

    let start = instant::Instant::now();
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => match peer_uid_of(&stream) {
                Some(uid) if uid == peer_uid => break stream,
                other => {
                    log::warn!("Relay: refused a connection from uid {other:?}");
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if start.elapsed() >= MEET_TIMEOUT {
                    anyhow::bail!("relay: no proxy connected within {MEET_TIMEOUT:?}");
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(e) => return Err(e.into()),
        }
    };
    // One connection is all there is: nobody else finds a socket to try.
    drop(listener);
    drop(cleanup);
    stream.set_nonblocking(false)?;
    log::info!("Relay: proxy connected, bridging stdio");
    proxy::bridge_stdio_to_stream(stream)
}

/// Entry point for `remote-server-proxy --via`: connects to the relay's socket, ensures
/// the daemon of the user it runs as, and carries bytes between the two.
pub fn run_proxy_via(identity_key: &str, via: &Path) -> anyhow::Result<()> {
    // The shell that started this goes on without it, and may end before it.
    // SAFETY: setsid(2) only detaches the process from its session; it fails harmlessly
    // when the process already leads one.
    unsafe {
        libc::setsid();
    }

    let start = instant::Instant::now();
    let relay = loop {
        match UnixStream::connect(via) {
            Ok(stream) => break stream,
            Err(e) => {
                if start.elapsed() >= MEET_TIMEOUT {
                    anyhow::bail!("no relay at {}: {e}", via.display());
                }
                std::thread::sleep(POLL_INTERVAL);
            }
        }
    };
    let daemon = UnixStream::connect(proxy::ensure_daemon(identity_key)?)?;
    bridge_streams(relay, daemon)
}

/// Gives the process the environment of the user it runs as: that user's home directory
/// and name, and none of the variables that point into another user's directories. Without
/// it, a daemon started from `sudo -s` would keep its socket, logs and state in the home of
/// the user who ran `sudo`, as files that user can no longer write.
///
/// Call it before the process starts threads or reads its environment.
pub fn use_own_user_environment() {
    // SAFETY: getpwuid(3) returns a pointer to static storage or null; the strings are
    // copied before any other call that could overwrite it.
    let (home, name) = unsafe {
        let entry = libc::getpwuid(libc::geteuid());
        if entry.is_null() {
            return;
        }
        (
            CStr::from_ptr((*entry).pw_dir).to_owned(),
            CStr::from_ptr((*entry).pw_name).to_owned(),
        )
    };
    // SAFETY: called at the start of the process, before other threads exist.
    unsafe {
        if let Ok(home) = home.into_string() {
            std::env::set_var("HOME", home);
        }
        if let Ok(name) = name.into_string() {
            std::env::set_var("USER", &name);
            std::env::set_var("LOGNAME", &name);
        }
        for variable in USER_DIRECTORY_VARIABLES {
            std::env::remove_var(variable);
        }
    }
}

/// Copies bytes both ways between two sockets until either ends, then closes both.
fn bridge_streams(a: UnixStream, b: UnixStream) -> anyhow::Result<()> {
    fn copy_then_close(mut from: UnixStream, mut to: UnixStream) {
        let _ = std::io::copy(&mut from, &mut to);
        let _ = from.shutdown(std::net::Shutdown::Both);
        let _ = to.shutdown(std::net::Shutdown::Both);
    }
    let (a_to_b, b_to_a) = ((a.try_clone()?, b.try_clone()?), (b, a));
    let forward = std::thread::Builder::new()
        .name("proxy-relay-fwd".into())
        .spawn(move || copy_then_close(a_to_b.0, a_to_b.1))?;
    let backward = std::thread::Builder::new()
        .name("proxy-daemon-fwd".into())
        .spawn(move || copy_then_close(b_to_a.0, b_to_a.1))?;
    let _ = forward.join();
    let _ = backward.join();
    Ok(())
}

/// The uid of the host's user `name`.
fn uid_of_user(name: &str) -> Option<libc::uid_t> {
    let name = CString::new(name).ok()?;
    // SAFETY: getpwnam(3) returns a pointer to static storage or null, read at once.
    unsafe {
        let entry = libc::getpwnam(name.as_ptr());
        (!entry.is_null()).then(|| (*entry).pw_uid)
    }
}

/// The uid of the process at the other end of a connected Unix socket, as the kernel
/// recorded it when the connection was made.
fn peer_uid_of(stream: &UnixStream) -> Option<libc::uid_t> {
    let fd = stream.as_raw_fd();
    cfg_if::cfg_if! {
        if #[cfg(any(target_os = "linux", target_os = "android"))] {
            let mut credentials = libc::ucred { pid: 0, uid: 0, gid: 0 };
            let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
            // SAFETY: the buffer is a `ucred` of the length passed.
            let status = unsafe {
                libc::getsockopt(
                    fd,
                    libc::SOL_SOCKET,
                    libc::SO_PEERCRED,
                    (&raw mut credentials).cast(),
                    &raw mut length,
                )
            };
            (status == 0).then_some(credentials.uid)
        } else {
            let mut uid: libc::uid_t = 0;
            let mut gid: libc::gid_t = 0;
            // SAFETY: both pointers are valid for writes.
            let status = unsafe { libc::getpeereid(fd, &raw mut uid, &raw mut gid) };
            (status == 0).then_some(uid)
        }
    }
}

/// Removes the relay's socket and its directory when dropped.
struct RemoveOnDrop {
    socket: std::path::PathBuf,
    directory: std::path::PathBuf,
}

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_dir(&self.directory);
    }
}

#[cfg(test)]
#[path = "relay_tests.rs"]
mod tests;
