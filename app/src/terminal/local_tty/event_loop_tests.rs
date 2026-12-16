use std::borrow::Cow;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use instant::Instant;
use mio::unix::SourceFd;
use parking_lot::{FairMutex, Mutex};
use rand::rngs::StdRng;
use rand::{Rng as _, SeedableRng as _};
use warp_terminal::SizeInfo;
use warp_terminal::event_listener::ChannelEventListener;
use warp_terminal::local_tty::event_loop::{EventLoop, PTY_TOKEN, SIGNALS_TOKEN};
use warp_terminal::local_tty::{ChildEvent, EventedPty, EventedReadWrite, mio_channel};
use warp_terminal::model::index::VisibleRow;
use warp_terminal::writeable_pty::Message;

use crate::terminal::TerminalModel;
use crate::terminal::shared_session::SharedSessionStatus;
use crate::terminal::shared_session::protocol::OrderedTerminalEventType;

/// How long a test waits for the event loop before calling it stuck.
const TIMEOUT: Duration = Duration::from_secs(10);

fn test_terminal() -> Arc<FairMutex<TerminalModel>> {
    Arc::new(FairMutex::new(TerminalModel::mock(None, None)))
}

/// Output that never runs dry, as from a program like `yes` that writes faster than the
/// terminal parses: every read fills the buffer and none returns `WouldBlock`.
struct EndlessOutput;

impl Read for EndlessOutput {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        for (byte, output) in buf.iter_mut().zip(b"y\r".iter().cycle()) {
            *byte = *output;
        }
        Ok(buf.len())
    }
}

/// Records what the event loop writes to the PTY.
#[derive(Clone, Default)]
struct RecordedInput(Arc<Mutex<Vec<u8>>>);

impl Write for RecordedInput {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A PTY with output from `reader`. `socket` stands in for its file descriptor.
struct TestPty<R> {
    socket: UnixStream,
    reader: R,
    writer: RecordedInput,
    /// How the loop ended the PTY: "kill" or "release".
    ended: Arc<Mutex<Vec<&'static str>>>,
}

impl<R: Read> EventedReadWrite for TestPty<R> {
    type Reader = R;
    type Writer = RecordedInput;

    fn register(&mut self, poll: &mio::Poll, interest: mio::Interest) -> io::Result<()> {
        poll.registry()
            .register(&mut SourceFd(&self.socket.as_raw_fd()), PTY_TOKEN, interest)
    }

    fn reregister(&mut self, poll: &mio::Poll, interest: mio::Interest) -> io::Result<()> {
        poll.registry()
            .reregister(&mut SourceFd(&self.socket.as_raw_fd()), PTY_TOKEN, interest)
    }

    fn deregister(&mut self, poll: &mio::Poll) -> io::Result<()> {
        poll.registry()
            .deregister(&mut SourceFd(&self.socket.as_raw_fd()))
    }

    fn reader(&mut self) -> &mut R {
        &mut self.reader
    }

    fn read_token(&self) -> mio::Token {
        PTY_TOKEN
    }

    fn writer(&mut self) -> &mut RecordedInput {
        &mut self.writer
    }

    fn write_token(&self) -> mio::Token {
        PTY_TOKEN
    }
}

impl<R: Read> EventedPty for TestPty<R> {
    fn child_event_token(&self) -> mio::Token {
        SIGNALS_TOKEN
    }

    fn next_child_event(&mut self) -> Option<ChildEvent> {
        None
    }

    fn on_resize(&mut self, _size: &SizeInfo) {}

    fn kill(self) -> anyhow::Result<()> {
        self.ended.lock().push("kill");
        Ok(())
    }

    fn release(self) -> anyhow::Result<()> {
        self.ended.lock().push("release");
        Ok(())
    }
}

/// Starts an event loop, and returns the other end of the socket that its PTY is registered by.
fn spawn_event_loop<R: Read + Send + 'static>(
    terminal: Arc<FairMutex<TerminalModel>>,
    reader: impl FnOnce(&UnixStream) -> R,
    input: RecordedInput,
) -> (UnixStream, mio_channel::Sender<Message>, JoinHandle<()>) {
    let (socket, peer) = UnixStream::pair().expect("socket pair is created");
    socket
        .set_nonblocking(true)
        .expect("socket is made non-blocking");
    let pty = TestPty {
        reader: reader(&socket),
        socket,
        writer: input,
        ended: Default::default(),
    };
    let (tx, rx) = mio_channel::channel();
    let event_loop = EventLoop::new(terminal, ChannelEventListener::new_for_test(), pty, rx);
    (peer, tx, event_loop.spawn())
}

/// A released PTY is not killed: zmx serves the shell now.
#[test]
fn release_leaves_the_shell_running() {
    let terminal = test_terminal();
    let (socket, mut peer) = UnixStream::pair().expect("socket pair is created");
    socket
        .set_nonblocking(true)
        .expect("socket is made non-blocking");
    let ended = Arc::new(Mutex::new(Vec::new()));
    let pty = TestPty {
        reader: output_of(&socket),
        socket,
        writer: RecordedInput::default(),
        ended: ended.clone(),
    };
    let (tx, rx) = mio_channel::channel();
    let handle = EventLoop::new(
        terminal.clone(),
        ChannelEventListener::new_for_test(),
        pty,
        rx,
    )
    .spawn();
    peer.write_all(b"before").expect("output is written");

    assert!(tx.send(Message::Release).is_ok());
    assert!(handle.join().is_ok());

    assert_eq!(ended.lock().as_slice(), ["release"]);
}

/// Reads the output that is written to the other end of the socket.
fn output_of(socket: &UnixStream) -> UnixStream {
    socket.try_clone().expect("socket is cloned")
}

fn wait_until(what: &str, mut is_done: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !is_done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn input_and_shutdown_are_handled_while_output_never_stops() {
    let input = RecordedInput::default();
    let (mut peer, tx, handle) =
        spawn_event_loop(test_terminal(), |_| EndlessOutput, input.clone());
    peer.write_all(b"y").expect("socket is made readable");

    assert!(tx.send(Message::Input(Cow::Borrowed(b"\x03"))).is_ok());
    let deadline = Instant::now() + TIMEOUT;
    while input.0.lock().is_empty() {
        assert!(
            Instant::now() < deadline,
            "input was not written while the PTY kept producing output"
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(input.0.lock().as_slice(), b"\x03");

    assert!(tx.send(Message::Shutdown).is_ok());
    let (joined_tx, joined_rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = joined_tx.send(handle.join().is_ok());
    });
    assert_eq!(
        joined_rx.recv_timeout(TIMEOUT),
        Ok(true),
        "the event loop did not shut down while the PTY kept producing output"
    );
}

/// Sends output in pieces of all sizes, with and without pauses between them, and checks that the
/// terminal gets all of it in order and that its answers are written back.
#[test]
fn output_in_pieces_is_parsed_whole_and_in_order() {
    let mut rng = StdRng::seed_from_u64(7);
    let mut pieces = Vec::new();
    let mut requests = 0;
    for piece in 0..400 {
        let len = match rng.gen_range(0..10) {
            0..=4 => rng.gen_range(1..40),
            5..=7 => rng.gen_range(1_000..9_000),
            _ => rng.gen_range(60_000..200_000),
        };
        let mut bytes = format!("<{piece}>").into_bytes();
        bytes.extend((0..len).map(|_| rng.gen_range(b'a'..=b'z')));
        if rng.gen_bool(0.3) {
            bytes.extend(b"\x1b[?2026hin one go\x1b[?2026l");
        }
        if rng.gen_bool(0.3) {
            bytes.extend(b"\x1b[5n");
            requests += 1;
        }
        let pause = rng.gen_bool(0.2).then(|| rng.gen_range(0..5_000));
        pieces.push((bytes, pause.map(Duration::from_micros)));
    }
    let expected = pieces
        .iter()
        .flat_map(|(bytes, _)| bytes.iter().copied())
        .collect::<Vec<_>>();

    let terminal = test_terminal();
    let (events_tx, events) = async_channel::unbounded();
    {
        let mut terminal = terminal.lock();
        terminal.set_shared_session_status(SharedSessionStatus::ActiveSharer);
        terminal.set_ordered_terminal_events_for_shared_session_tx(events_tx);
    }
    let input = RecordedInput::default();
    let (mut peer, tx, handle) = spawn_event_loop(terminal.clone(), output_of, input.clone());
    for (bytes, pause) in pieces {
        peer.write_all(&bytes).expect("output is written");
        if let Some(pause) = pause {
            thread::sleep(pause);
        }
    }

    let mut parsed = Vec::new();
    wait_until("the output to be parsed", || {
        while let Ok(event) = events.try_recv() {
            if let OrderedTerminalEventType::PtyBytesRead { bytes } = event {
                parsed.extend(bytes);
            }
        }
        parsed.len() >= expected.len()
    });
    assert!(parsed == expected, "the output was not parsed as written");

    let answers = b"\x1b[0n".repeat(requests);
    wait_until("the answers", || input.0.lock().len() >= answers.len());
    assert!(*input.0.lock() == answers);

    assert!(tx.send(Message::Shutdown).is_ok());
    assert!(handle.join().is_ok());
}

/// A synchronized update that never ends is shown after a while, without further output.
#[test]
fn unfinished_synchronized_update_is_shown_after_its_timeout() {
    let terminal = test_terminal();
    let (mut peer, tx, handle) =
        spawn_event_loop(terminal.clone(), output_of, RecordedInput::default());
    peer.write_all(b"\x1b[?1049h\x1b[H\x1b[?2026hx")
        .expect("output is written");

    let first_char = || {
        let terminal = terminal.lock();
        terminal.alt_screen().grid_handler().grid_storage()[VisibleRow(0)][0].c
    };
    wait_until("the update to be shown", || first_char() == 'x');

    assert!(tx.send(Message::Shutdown).is_ok());
    assert!(handle.join().is_ok());
}

/// What was read before the event loop ends is parsed, however little time there was for it.
#[test]
fn output_read_before_the_end_is_parsed() {
    let terminal = test_terminal();
    let locked = terminal.lock();
    let (mut peer, tx, handle) =
        spawn_event_loop(terminal.clone(), output_of, RecordedInput::default());
    // While the terminal is locked the output can be read, but not parsed. The parser waits with the
    // first piece, the second one waits behind it.
    for piece in [&b"\x1b[?1049h\x1b[Hla"[..], b"st"] {
        peer.write_all(piece).expect("output is written");
        thread::sleep(Duration::from_millis(100));
    }
    assert!(tx.send(Message::Shutdown).is_ok());
    thread::sleep(Duration::from_millis(50));
    assert!(!handle.is_finished());
    drop(locked);
    assert!(handle.join().is_ok());

    let terminal = terminal.lock();
    let row = &terminal.alt_screen().grid_handler().grid_storage()[VisibleRow(0)];
    let text = (0..4).map(|column| row[column].c).collect::<String>();
    assert_eq!(text, "last");
}
