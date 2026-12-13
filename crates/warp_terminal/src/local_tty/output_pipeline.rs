// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Reads a PTY's output on one thread and parses it on another.
//!
//! The kernel hands out little of a PTY's output at a time (about 1 KiB on macOS, 4 KiB on Linux),
//! and the program at the other end stands still while that little is not read. With one thread for
//! both, the program waits while its output is parsed, and the parser waits while the program
//! writes. Here the event loop only gathers output into batches, as large as the program fills them
//! without a pause, while a thread of its own parses the batches before.

use std::io::{self, ErrorKind, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use instant::Instant;
use parking_lot::FairMutex;

use super::event_loop::ActiveTerminal;
use super::mio_channel;
use crate::event_listener::ChannelEventListener;
use crate::model::ansi;

/// The most bytes in a batch. The terminal stays locked while one is parsed.
const BATCH_SIZE: usize = 64 * 1024;

/// How many batches there are, the one being filled included. When all wait to be parsed, nothing
/// more is read, and the program at the other end of the PTY has to wait.
const MAX_BATCHES: usize = 4;

/// With this many bytes a batch is part of a longer output, and more is waited for. Less is the
/// answer to a key or the like, and is parsed at once.
const LONG_OUTPUT: usize = 1024;

/// How often a read is tried again at once when a long output pauses. The program usually writes on
/// within microseconds, sooner than this thread could sleep and wake up.
const READ_RETRIES: usize = 16;

/// How long to wait for a long output to go on after that, while the parser is busy anyway.
const PAUSE_TIMEOUT: Duration = Duration::from_millis(1);

/// How long a batch is held back over all of its pauses together.
const MAX_HOLD: Duration = Duration::from_millis(3);

struct Batch {
    bytes: Box<[u8]>,
    len: usize,
}

/// How far the parser is.
#[derive(Default)]
struct Progress {
    /// The batches that were handed to the parser and are not parsed yet.
    unparsed: AtomicUsize,

    /// The parser wakes the event loop up when fewer batches than this are left to parse.
    wake_below: AtomicUsize,
}

/// The parser's thread is gone.
#[derive(Debug)]
pub(super) struct ParserStopped;

/// The event loop's side of the pipeline.
pub(super) struct OutputPipeline {
    to_parser: mpsc::Sender<Batch>,
    parsed: mpsc::Receiver<Box<[u8]>>,
    responses: mpsc::Receiver<Vec<u8>>,
    progress: Arc<Progress>,
    parser: JoinHandle<()>,

    /// The batch being filled.
    batch: Option<Batch>,

    /// How many batches have been allocated.
    batches: usize,

    /// Since when the batch being filled is held back in case more output follows.
    held_since: Option<Instant>,

    /// Whether all batches wait to be parsed.
    is_full: bool,
}

impl OutputPipeline {
    /// Starts the thread that parses. It wakes the event loop up through `waker`.
    pub fn spawn<M: ActiveTerminal + 'static>(
        terminal: Arc<FairMutex<M>>,
        event_listener: ChannelEventListener,
        waker: mio_channel::WakeHandle,
    ) -> io::Result<Self> {
        let (to_parser, batches) = mpsc::channel();
        let (parsed_tx, parsed) = mpsc::channel();
        let (responses_tx, responses) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let parser = Parser {
            terminal,
            event_listener,
            waker,
            batches,
            parsed: parsed_tx,
            responses: responses_tx,
            progress: progress.clone(),
            processor: ansi::Processor::new(),
        };
        #[cfg(test)]
        let feature_flag_overrides = warp_features::get_overrides();
        let parser = thread::Builder::new()
            .name("PTY parser".into())
            .spawn(move || {
                // Make sure any overridden feature flags are also overridden in this thread.
                #[cfg(test)]
                warp_features::set_overrides(feature_flag_overrides);

                raise_thread_priority();
                parser.run();
            })?;
        Ok(Self {
            to_parser,
            parsed,
            responses,
            progress,
            parser,
            batch: None,
            batches: 0,
            held_since: None,
            is_full: false,
        })
    }

    /// Whether the event loop has to wait for the parser before it can read on.
    pub fn is_full(&self) -> bool {
        self.is_full
    }

    /// How long the event loop may wait for events; `None` when for as long as it takes.
    pub fn poll_timeout(&self) -> Option<Duration> {
        self.held_since.map(|_| PAUSE_TIMEOUT)
    }

    /// To be called when the event loop has waited for events.
    pub fn after_poll(&mut self) {
        self.progress.wake_below.store(0, Ordering::SeqCst);
        self.is_full = false;
    }

    /// What the terminal answers to the output parsed so far, such as reports of the cursor's
    /// position.
    pub fn responses(&self) -> impl Iterator<Item = Vec<u8>> + '_ {
        self.responses.try_iter()
    }

    /// Reads from `pty` until the batch is full or there is nothing left to read, which sets
    /// `can_read` to `false`.
    pub fn read(&mut self, pty: &mut impl Read, can_read: &mut bool) -> io::Result<()> {
        let Some(batch) = self.batch_to_fill() else {
            self.is_full = true;
            return Ok(());
        };
        let mut retries = 0;
        while batch.len < batch.bytes.len() {
            match pty.read(&mut batch.bytes[batch.len..]) {
                Ok(0) => {
                    *can_read = false;
                    break;
                }
                Ok(read) => {
                    batch.len += read;
                    retries = 0;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if batch.len < LONG_OUTPUT || retries == READ_RETRIES {
                        *can_read = false;
                        break;
                    }
                    retries += 1;
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Hands the batch to the parser, unless a longer output seems to go on and the parser is busy
    /// with the batches before. `paused` says that nothing has followed since it was held back.
    pub fn hand_over(&mut self, paused: bool) -> Result<(), ParserStopped> {
        let Some(batch) = self.batch.as_ref().filter(|batch| batch.len > 0) else {
            return Ok(());
        };
        let is_complete = batch.len == batch.bytes.len() || batch.len < LONG_OUTPUT || paused || {
            let held_since = *self.held_since.get_or_insert_with(Instant::now);
            held_since.elapsed() >= MAX_HOLD
        };
        if !is_complete {
            // First ask to be woken up, then look whether there is still something to wait for:
            // the parser does the two in the opposite order.
            self.progress.wake_below.store(1, Ordering::SeqCst);
            if self.progress.unparsed.load(Ordering::SeqCst) > 0 {
                return Ok(());
            }
            self.progress.wake_below.store(0, Ordering::SeqCst);
        }
        self.send_batch()
    }

    /// Whether a batch is held back.
    pub fn is_holding(&self) -> bool {
        self.held_since.is_some()
    }

    /// Has everything read so far parsed and ends the parser's thread.
    pub fn finish(mut self) {
        if self.batch.as_ref().is_some_and(|batch| batch.len > 0) {
            let _ = self.send_batch();
        }
        drop(self.to_parser);
        if self.parser.join().is_err() {
            log::error!("The thread that parses the PTY's output panicked");
        }
    }

    fn send_batch(&mut self) -> Result<(), ParserStopped> {
        self.held_since = None;
        let Some(batch) = self.batch.take() else {
            return Ok(());
        };
        self.progress.unparsed.fetch_add(1, Ordering::SeqCst);
        self.to_parser.send(batch).map_err(|_| ParserStopped)
    }

    /// The batch being filled or an empty one. `None` when all wait to be parsed; the parser then
    /// wakes the event loop up once it is done with one.
    fn batch_to_fill(&mut self) -> Option<&mut Batch> {
        if self.batch.is_none() {
            let bytes = match self.parsed.try_recv() {
                Ok(bytes) => bytes,
                Err(_) if self.batches < MAX_BATCHES => {
                    self.batches += 1;
                    vec![0; BATCH_SIZE].into_boxed_slice()
                }
                Err(_) => {
                    // In this order for the same reason as in `hand_over`.
                    self.progress
                        .wake_below
                        .store(MAX_BATCHES, Ordering::SeqCst);
                    let bytes = self.parsed.try_recv().ok()?;
                    self.progress.wake_below.store(0, Ordering::SeqCst);
                    bytes
                }
            };
            self.batch = Some(Batch { bytes, len: 0 });
        }
        self.batch.as_mut()
    }
}

/// The parser's side of the pipeline.
struct Parser<M> {
    terminal: Arc<FairMutex<M>>,
    event_listener: ChannelEventListener,
    waker: mio_channel::WakeHandle,
    batches: mpsc::Receiver<Batch>,
    parsed: mpsc::Sender<Box<[u8]>>,
    responses: mpsc::Sender<Vec<u8>>,
    progress: Arc<Progress>,
    processor: ansi::Processor,
}

impl<M: ActiveTerminal> Parser<M> {
    fn run(mut self) {
        loop {
            // A synchronized update that takes too long is shown as far as it has come.
            let batch = match self.processor.sync_output_remaining_timeout() {
                Some(timeout) if timeout.is_zero() => {
                    self.finish_sync_output();
                    continue;
                }
                Some(timeout) => match self.batches.recv_timeout(timeout) {
                    Ok(batch) => batch,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                },
                None => match self.batches.recv() {
                    Ok(batch) => batch,
                    Err(_) => break,
                },
            };
            self.parse(&batch.bytes[..batch.len]);

            // The event loop may be gone already, and then needs none of this.
            let _ = self.parsed.send(batch.bytes);
            let left = self.progress.unparsed.fetch_sub(1, Ordering::SeqCst) - 1;
            if left < self.progress.wake_below.load(Ordering::SeqCst) {
                self.waker.wake();
            }
        }
    }

    fn parse(&mut self, bytes: &[u8]) {
        let mut responses = Vec::new();
        self.processor
            .parse_bytes(&mut *self.terminal.lock(), bytes, &mut responses);
        self.respond(responses);

        // Queue a terminal redraw if we processed some number of non-(synchronized output) bytes.
        if bytes.len() > self.processor.sync_output_buffer_len().unwrap_or(0) {
            self.event_listener.send_wakeup_event();
        }
    }

    fn finish_sync_output(&mut self) {
        let mut responses = Vec::new();
        self.processor
            .finish_sync_output(&mut *self.terminal.lock(), &mut responses);
        self.respond(responses);
    }

    fn respond(&self, responses: Vec<u8>) {
        if !responses.is_empty() && self.responses.send(responses).is_ok() {
            self.waker.wake();
        }
    }
}

/// Has the scheduler treat the calling thread as one whose work the user is waiting for. The
/// threads of the pipeline take turns every few microseconds, and on macOS a thread without such a
/// class may be put on an efficiency core, which wakes up late.
pub(super) fn raise_thread_priority() {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: the call only concerns the calling thread.
        let result = unsafe {
            libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0)
        };
        if result != 0 {
            log::warn!("Failed to set the thread's quality of service: {result}");
        }
    }
}
