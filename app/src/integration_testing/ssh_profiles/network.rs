// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! A network between ssh and the test's sshd that can go down as a real one does: a relay on
//! 127.0.0.1 that, while down, passes nothing and closes nothing. ssh then hears nothing
//! from the host, and learns that the connection is lost only when its keepalives go
//! unanswered; a connection made while it is down opens and is never answered, so the
//! attempt ends only at ssh's connect timeout. Nothing outside the test's process changes.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use warpui::integration::TestStep;

struct Network {
    port: u16,
    down: Arc<AtomicBool>,
    /// The connections made while the network was down, held open and never answered.
    held: Arc<Mutex<Vec<TcpStream>>>,
}

static NETWORK: OnceLock<Network> = OnceLock::new();

/// The port ssh connects to, to reach the test's sshd on `target` through the network. The
/// relay starts at the first call.
pub(super) fn network_port(target: u16) -> u16 {
    NETWORK
        .get_or_init(|| {
            let listener = TcpListener::bind("127.0.0.1:0").expect("the relay listens");
            let port = listener.local_addr().expect("the relay's address").port();
            let down = Arc::new(AtomicBool::new(false));
            let held = Arc::new(Mutex::new(Vec::new()));
            let (relay_down, relay_held) = (down.clone(), held.clone());
            std::thread::spawn(move || {
                for client in listener.incoming().flatten() {
                    if relay_down.load(Ordering::SeqCst) {
                        relay_held
                            .lock()
                            .expect("the held connections")
                            .push(client);
                        continue;
                    }
                    let Ok(server) = TcpStream::connect(("127.0.0.1", target)) else {
                        continue;
                    };
                    for (from, to) in [
                        (client.try_clone(), server.try_clone()),
                        (server.try_clone(), client.try_clone()),
                    ] {
                        let (Ok(from), Ok(to)) = (from, to) else {
                            continue;
                        };
                        let down = relay_down.clone();
                        std::thread::spawn(move || pass(from, to, &down));
                    }
                }
            });
            Network { port, down, held }
        })
        .port
}

/// Passes what `from` sends on to `to` while the network is up, and drops it while it is
/// down. An end the network did not carry is not passed on either.
fn pass(mut from: TcpStream, mut to: TcpStream, down: &AtomicBool) {
    let mut buffer = [0u8; 16 * 1024];
    loop {
        match from.read(&mut buffer) {
            Ok(0) | Err(_) => {
                if !down.load(Ordering::SeqCst) {
                    let _ = to.shutdown(Shutdown::Write);
                }
                return;
            }
            Ok(read) => {
                if !down.load(Ordering::SeqCst) && to.write_all(&buffer[..read]).is_err() {
                    return;
                }
            }
        }
    }
}

fn set_down(down: bool) {
    let network = NETWORK.get().expect("the test's network runs");
    network.down.store(down, Ordering::SeqCst);
    if !down {
        // A connection made while the network was down was never answered: ssh gave it up.
        network.held.lock().expect("the held connections").clear();
    }
}

/// The network goes down: nothing passes between ssh and the sshd, and nothing is closed.
pub(super) fn network_down() -> TestStep {
    TestStep::new("Take the network down")
        .with_action(|_, _, _| set_down(true))
        .set_post_step_pause(Duration::from_millis(300))
}

/// The network is up again, for the connections made from now on.
pub(super) fn network_up() -> TestStep {
    TestStep::new("Bring the network up again")
        .with_action(|_, _, _| set_down(false))
        .set_post_step_pause(Duration::from_millis(300))
}
