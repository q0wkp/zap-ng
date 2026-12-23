// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use super::*;

/// A stand-in for `ssh` that runs its last argument with `sh`, as the remote shell would,
/// and writes its other arguments to `<directory>/arguments`.
fn fake_ssh(directory: &std::path::Path) -> std::path::PathBuf {
    let program = directory.join("ssh");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > {}/arguments\nfor argument; do last=$argument; done\nexec sh -c \"$last\"\n",
            directory.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program
}

struct Fixture {
    _directory: tempfile::TempDir,
    tunnels: Tunnels,
    executor: Arc<executor::Background>,
    conn_id: ConnectionId,
    conn_tx: async_channel::Sender<ServerMessage>,
    conn_rx: async_channel::Receiver<ServerMessage>,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let (conn_tx, conn_rx) = async_channel::unbounded();
        Self {
            tunnels: Tunnels::with_program(fake_ssh(directory.path())),
            _directory: directory,
            executor: Arc::new(executor::Background::default()),
            conn_id: uuid::Uuid::new_v4(),
            conn_tx,
            conn_rx,
        }
    }

    fn open(&mut self, tunnel_id: u64, command: &str, window: u32) -> OpenTunnelResponse {
        self.tunnels.open(
            self.conn_id,
            OpenTunnel {
                tunnel_id,
                control_path: "/home/dev/.ssh/1".to_owned(),
                purpose: TunnelPurpose::Command.into(),
                command: command.to_owned(),
                window,
            },
            self.conn_tx.clone(),
            &self.executor,
        )
    }

    async fn next(&self) -> server_message::Message {
        tokio::time::timeout(Duration::from_secs(20), self.conn_rx.recv())
            .await
            .expect("the daemon sent a message in time")
            .unwrap()
            .message
            .unwrap()
    }

    /// The next bytes of the command's standard output. Its standard error, which ends
    /// whenever the command closes it, is passed over.
    async fn next_stdout(&self) -> Vec<u8> {
        loop {
            if let server_message::Message::TunnelOutput(output) = self.next().await
                && output.stream() == TunnelStream::Stdout
                && !output.data.is_empty()
            {
                return output.data;
            }
        }
    }

    /// Everything the tunnel sends until its command ends: its standard output, its
    /// standard error and its exit code.
    async fn until_closed(&self) -> (Vec<u8>, Vec<u8>, Option<i32>) {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        loop {
            match self.next().await {
                server_message::Message::TunnelOutput(output) => match output.stream() {
                    TunnelStream::Stderr => stderr.extend(output.data),
                    _ => stdout.extend(output.data),
                },
                server_message::Message::TunnelClosed(closed) => {
                    return (stdout, stderr, closed.exit_code);
                }
                _ => {}
            }
        }
    }
}

fn succeeded(response: &OpenTunnelResponse) -> bool {
    matches!(
        response.result,
        Some(open_tunnel_response::Result::Success(_))
    )
}

#[test]
fn ssh_only_joins_the_connection_behind_the_socket() {
    let arguments =
        ssh_arguments("/home/dev/.ssh/42", TunnelPurpose::Command, "uname -sm").unwrap();

    assert_eq!(
        arguments,
        [
            "-o",
            "BatchMode=yes",
            "-o",
            "ControlMaster=no",
            "-o",
            "ForwardAgent=no",
            "-o",
            "ClearAllForwardings=yes",
            "-q",
            "-o",
            "PasswordAuthentication=no",
            "-o",
            "ForwardX11=no",
            "-o",
            "ControlPath=/home/dev/.ssh/42",
            "placeholder@placeholder",
            "uname -sm",
        ]
    );
}

#[test]
fn stopping_a_master_runs_no_command() {
    let arguments = ssh_arguments("/home/dev/.ssh/42", TunnelPurpose::StopMaster, "").unwrap();

    assert_eq!(&arguments[..2], ["-O", "exit"]);
    assert_eq!(arguments.last().unwrap(), "placeholder@placeholder");
}

#[test]
fn a_socket_path_must_be_absolute_and_a_command_given() {
    assert!(ssh_arguments("relative/socket", TunnelPurpose::Command, "true").is_err());
    assert!(ssh_arguments("-oProxyCommand=evil", TunnelPurpose::Command, "true").is_err());
    assert!(ssh_arguments("/s\nx", TunnelPurpose::Command, "true").is_err());
    assert!(ssh_arguments("/s", TunnelPurpose::Command, "").is_err());
}

#[tokio::test]
async fn a_command_gets_its_input_and_returns_output_and_exit_code() {
    let mut fixture = Fixture::new();
    assert!(succeeded(&fixture.open(
        1,
        "cat; echo problem >&2; exit 7",
        WINDOW
    )));

    fixture.tunnels.input(
        fixture.conn_id,
        TunnelInput {
            tunnel_id: 1,
            data: b"through the parent".to_vec(),
            eof: true,
        },
    );
    let (stdout, stderr, exit_code) = fixture.until_closed().await;

    assert_eq!(stdout, b"through the parent");
    assert_eq!(stderr, b"problem\n");
    assert_eq!(exit_code, Some(7));
}

#[tokio::test]
async fn a_command_that_ends_does_not_wait_for_its_input_to_end() {
    let mut fixture = Fixture::new();
    assert!(succeeded(&fixture.open(1, "echo done", WINDOW)));

    let (stdout, _, exit_code) = fixture.until_closed().await;

    assert_eq!(stdout, b"done\n");
    assert_eq!(exit_code, Some(0));
}

#[tokio::test]
async fn output_stops_at_the_window_until_the_client_grants_more() {
    let mut fixture = Fixture::new();
    assert!(succeeded(&fixture.open(1, "printf 0123456789", 4)));

    assert_eq!(fixture.next_stdout().await, b"0123");
    let more = tokio::time::timeout(Duration::from_millis(300), fixture.next_stdout()).await;
    assert!(more.is_err(), "sent past the window: {more:?}");

    fixture.tunnels.window(
        fixture.conn_id,
        TunnelWindow {
            tunnel_id: 1,
            stream: TunnelStream::Stdout.into(),
            credit: 100,
        },
    );
    let (rest, _, exit_code) = fixture.until_closed().await;
    assert_eq!(rest, b"456789");
    assert_eq!(exit_code, Some(0));
}

#[tokio::test]
async fn written_input_is_granted_back_to_the_client() {
    let mut fixture = Fixture::new();
    assert!(succeeded(&fixture.open(1, "cat >/dev/null", WINDOW)));

    fixture.tunnels.input(
        fixture.conn_id,
        TunnelInput {
            tunnel_id: 1,
            data: vec![b'x'; 1000],
            eof: false,
        },
    );

    match fixture.next().await {
        server_message::Message::TunnelWindow(window) => {
            assert_eq!(window.stream(), TunnelStream::Stdin);
            assert_eq!(window.credit, 1000);
        }
        other => panic!("expected a grant, got {other:?}"),
    }
}

#[tokio::test]
async fn a_client_that_sends_past_its_window_loses_the_tunnel() {
    let mut fixture = Fixture::new();
    // The command never reads, so nothing is granted back.
    assert!(succeeded(&fixture.open(1, "sleep 600", WINDOW)));

    for _ in 0..(WINDOW as usize / MAX_CHUNK) + 8 {
        fixture.tunnels.input(
            fixture.conn_id,
            TunnelInput {
                tunnel_id: 1,
                data: vec![0; MAX_CHUNK],
                eof: false,
            },
        );
    }

    assert_eq!(fixture.tunnels.open_count(), 0);
}

#[tokio::test]
async fn closing_a_tunnel_stops_its_command() {
    let mut fixture = Fixture::new();
    let marker = fixture._directory.path().join("still-running");
    assert!(succeeded(&fixture.open(
        1,
        &format!("echo started; sleep 2; touch {}", marker.display()),
        WINDOW
    )));
    assert_eq!(fixture.next_stdout().await, b"started\n");

    fixture.tunnels.close(fixture.conn_id, 1);

    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!marker.exists(), "the command went on after the close");
    assert_eq!(fixture.tunnels.open_count(), 0);
}

#[tokio::test]
async fn a_connection_takes_its_tunnels_with_it_and_leaves_the_others() {
    let mut fixture = Fixture::new();
    assert!(succeeded(&fixture.open(1, "sleep 600", WINDOW)));
    assert!(succeeded(&fixture.open(2, "sleep 600", WINDOW)));
    let other_connection = uuid::Uuid::new_v4();
    let (other_tx, _other_rx) = async_channel::unbounded();
    assert!(succeeded(&fixture.tunnels.open(
        other_connection,
        OpenTunnel {
            tunnel_id: 1,
            control_path: "/home/dev/.ssh/2".to_owned(),
            purpose: TunnelPurpose::Command.into(),
            command: "sleep 600".to_owned(),
            window: WINDOW,
        },
        other_tx,
        &fixture.executor,
    )));
    assert_eq!(fixture.tunnels.open_count(), 3);

    fixture.tunnels.close_connection(fixture.conn_id);

    assert_eq!(fixture.tunnels.open_count(), 1);
    fixture.tunnels.close_connection(other_connection);
}

#[tokio::test]
async fn a_tunnel_id_in_use_is_refused() {
    let mut fixture = Fixture::new();
    assert!(succeeded(&fixture.open(1, "sleep 600", WINDOW)));

    assert!(!succeeded(&fixture.open(1, "true", WINDOW)));

    fixture.tunnels.close_connection(fixture.conn_id);
}
