// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: made a logger wait for the previous logger's writer task to finish before reusing its path; renamed the Warp and Zap names to ZapNG.

use std::path::PathBuf;
use std::sync::{Arc, Weak};

use async_channel::Sender;
use async_fs::OpenOptions;
use futures::channel::oneshot;
use futures::AsyncWriteExt as _;
use zap_ng_ui::r#async::executor::{Background, BackgroundTask};

pub mod manager;

/// Shared state for a [`SimpleLogger`].
///
/// When all [`SimpleLogger`] clones are dropped, this is dropped too, which closes
/// the logging channel and lets the background writing task finish.
///
/// We also support explicit shutdown via [`SimpleLogger::close`]. That allows a
/// caller to mark a log stream as finished immediately, even if some incidental
/// clones are still alive briefly in background tasks or callback state.
pub(crate) struct LogFileWriter {
    log_tx: Sender<String>,
    _logging_task: BackgroundTask,
}

impl LogFileWriter {
    /// Returns true if the underlying channel has been closed.
    ///
    /// A closed writer is logically dead even if some [`Arc`] handles still
    /// exist, because it can no longer accept new log lines.
    pub(crate) fn is_closed(&self) -> bool {
        self.log_tx.is_closed()
    }
}

/// Resolves once a logger's background writing task has ended, at which point
/// it has written everything that was queued and no longer touches its file.
///
/// The task owns the sending half and never sends on it: the channel resolves
/// when the task drops it, however the task ends.
pub(crate) struct WriterFinished(oneshot::Receiver<()>);

impl WriterFinished {
    async fn wait(self) {
        let _ = self.0.await;
    }
}

/// A simple file-based logger for server stderr output.
/// Writes timestamped log entries to a file asynchronously.
#[derive(Clone)]
pub struct SimpleLogger {
    // Cheaply cloneable reference to the log file writer.
    writer: Arc<LogFileWriter>,
}

impl SimpleLogger {
    /// Creates a new logger that writes to the specified file path.
    /// The file is truncated on creation.
    ///
    /// `predecessor` is the previous logger of the same path, if there was one.
    /// Closing or dropping a logger only closes its channel: its task keeps
    /// writing the lines still queued. The new logger therefore opens (and
    /// truncates) the file only after the predecessor has finished, so the two
    /// never write to the file at the same time. Lines logged in the meantime
    /// wait in the new logger's channel.
    ///
    /// Also returns the [`WriterFinished`] of the new logger, to be handed to
    /// its own successor.
    pub(crate) fn new(
        log_path: PathBuf,
        executor: Arc<Background>,
        predecessor: Option<WriterFinished>,
    ) -> (Self, WriterFinished) {
        let (log_tx, log_rx) = async_channel::unbounded::<String>();
        let (finished_tx, finished_rx) = oneshot::channel::<()>();

        if let Some(directory) = log_path.parent() {
            let _ = std::fs::create_dir_all(directory);
        }

        let logging_task = executor.spawn(async move {
            // Held until the task ends, which is what resolves `WriterFinished`.
            let _finished_tx = finished_tx;
            if let Some(predecessor) = predecessor {
                predecessor.wait().await;
            }

            let mut log_file = match OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&log_path)
                .await
            {
                Ok(log_file) => log_file,
                Err(e) => {
                    log::warn!("Could not open file for logging: {:?}. {:?}", &log_path, e);
                    return;
                }
            };
            loop {
                match log_rx.recv().await {
                    Ok(log_line) => {
                        let _ = log_file
                            .write_all(
                                format!(
                                    "{} | {}\n",
                                    chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
                                    log_line
                                )
                                .as_bytes(),
                            )
                            .await;
                        // Flush after each line to ensure logs are visible immediately
                        let _ = log_file.flush().await;
                    }
                    Err(e) => {
                        log::warn!("SimpleLogger: channel closed: {e}");
                        break;
                    }
                }
            }

            // Final flush
            let _ = log_file.flush().await;
        });

        let logger = Self {
            writer: Arc::new(LogFileWriter {
                log_tx,
                _logging_task: logging_task,
            }),
        };
        (logger, WriterFinished(finished_rx))
    }

    /// Log a message to the file.
    pub fn log(&self, message: String) {
        let _ = self.writer.log_tx.try_send(message);
    }

    /// Explicitly close the logger channel before all clones are dropped.
    ///
    /// This is useful when the caller wants "this log stream is finished" to be
    /// a first-class state, rather than waiting for every clone to be dropped.
    /// For example, a failed connection attempt may want to write a final error
    /// line, close the stream immediately, and let a later retry reclaim the
    /// same log path even if some transient clones have not been dropped yet.
    ///
    /// This is a no-op if the channel is already closed. Shutdown also happens
    /// automatically when the last [`SimpleLogger`] clone is dropped.
    pub fn close(&self) {
        self.writer.log_tx.close();
    }

    /// Returns a weak reference to the shared writer, used by [`manager::LogManager`]
    /// to track liveness without preventing shutdown.
    pub(crate) fn downgrade(&self) -> Weak<LogFileWriter> {
        Arc::downgrade(&self.writer)
    }
}
