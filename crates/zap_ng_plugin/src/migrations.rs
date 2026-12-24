// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Migrations: the steps by which a plugin turns configuration an earlier version of the
//! application wrote into the form this version reads.
//!
//! The manifest lists the steps by number, and a file in the plugin's working directory holds
//! the last one done, so that whether anything is to be done is known without loading the
//! component. The steps not done yet are asked for with one call of the hook `migrate`. A step
//! that finds nothing in the old form succeeds, so any step can be run again.

use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::io::{Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::manifest::{Migration, Plugin};
use crate::run::{OverMemoryLimit, Run, Stopped};

/// The file, in a plugin's working directory, that holds the number of the last step done.
const RECORD_FILE_NAME: &str = "migrated";

/// How often a record another process holds is tried again.
const LOCK_RETRY: Duration = Duration::from_millis(100);

/// A step that was not done: what it would have converted is as it was, and it is tried again
/// on the next start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationFailure {
    pub step: u32,
    /// The part of the configuration the step converts, as the manifest names it.
    pub part: String,
    /// Why, for the user. It may quote the configuration, so it is not for the log.
    pub error: String,
    pub cause: FailureCause,
}

/// What a migration failed of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureCause {
    /// What [`MigrationFailure::error`] says.
    Error,
    /// The user stopped the plugin.
    Stopped,
    /// The plugin took more memory than the user lets it have.
    OverMemoryLimit,
}

impl FailureCause {
    fn of(error: &anyhow::Error) -> Self {
        if error.is::<Stopped>() {
            Self::Stopped
        } else if error.is::<OverMemoryLimit>() {
            Self::OverMemoryLimit
        } else {
            Self::Error
        }
    }
}

/// What the application gives a step besides the files, by what the step's manifest entry asks
/// for, and what it takes back from it.
pub trait MigrationData {
    /// What the step is given; `None` for one that asks for nothing. Asked only when the step
    /// is about to run, which it does not when this fails: a step is never told that there is
    /// nothing where something could not be read.
    fn given(&self, migration: &Migration) -> Result<Option<Value>, String>;
    /// Stores what the step gave back. The step counts as done only once this succeeded.
    fn take(&self, migration: &Migration, data: Value) -> Result<(), String>;
}

/// The payload of the hook `migrate`: the steps to run, in order.
#[derive(Serialize)]
struct Request {
    steps: Vec<RequestedStep>,
}

#[derive(Serialize)]
struct RequestedStep {
    step: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Value>,
}

/// What the hook answers: how each step it was asked for went.
#[derive(Deserialize)]
struct Answer {
    steps: Vec<AnsweredStep>,
}

#[derive(Deserialize)]
struct AnsweredStep {
    step: u32,
    /// Why the step was not done; absent when it was.
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    data: Option<Value>,
}

/// The migrations of one plugin on this machine.
pub struct Migrations<'a> {
    steps: &'a [Migration],
    id: &'a str,
    record: PathBuf,
}

fn record_path(work: &Path, id: &str) -> PathBuf {
    work.join(id).join(RECORD_FILE_NAME)
}

/// The last step done. `None` where nothing says so, also in a file that was only created;
/// what can't be read as a number counts as no step done.
fn parse_record(text: &str) -> Option<u32> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.parse().unwrap_or(0))
}

/// The record, held by one process at a time. The lock goes with the file handle, so a
/// process that dies holds nothing back.
struct LockedRecord(File);

impl LockedRecord {
    /// Opens the record once no other process holds it, or fails when `run` is stopped first.
    fn open(path: &Path, run: &Run) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("can't create {}", parent.display()))?;
        }
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .with_context(|| format!("can't open {}", path.display()))?;
        let _waiting = run.wait();
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) if run.is_stop_requested() => {
                    return Err(Stopped.into());
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(LOCK_RETRY),
                Err(TryLockError::Error(error)) => {
                    // Some network file systems have no locks. Going on is better than not
                    // converting.
                    log::warn!("Can't lock {}: {error}", path.display());
                    break;
                }
            }
        }
        Ok(Self(file))
    }

    fn read(&mut self) -> Result<Option<u32>> {
        let mut text = Vec::new();
        self.0.rewind()?;
        self.0.read_to_end(&mut text)?;
        Ok(parse_record(&String::from_utf8_lossy(&text)))
    }

    /// A crash halfway leaves an empty file, by which every step is run again.
    fn write(&mut self, step: u32) -> Result<()> {
        self.0.set_len(0)?;
        self.0.rewind()?;
        self.0.write_all(step.to_string().as_bytes())?;
        self.0.sync_all()?;
        Ok(())
    }
}

/// Has every step of the plugin `id` run on the next [`Migrations::run`], whatever was done
/// before: for when files of an earlier form are about to be put in place. Fails when `run` is
/// stopped while another process migrates.
pub fn run_migrations_again(work: &Path, id: &str, run: &Run) -> Result<()> {
    LockedRecord::open(&record_path(work, id), run)?.write(0)
}

impl<'a> Migrations<'a> {
    /// The migrations of `plugin`, whose working directory is in `work`.
    pub fn new(plugin: &'a Plugin, work: &Path) -> Self {
        Self {
            steps: &plugin.manifest.migrations,
            id: &plugin.manifest.id,
            record: record_path(work, &plugin.manifest.id),
        }
    }

    fn newest(&self) -> u32 {
        self.steps.last().map_or(0, |migration| migration.step)
    }

    /// Whether every step was done. Reads one small file; nothing of the plugin is loaded.
    pub fn are_done(&self) -> bool {
        self.steps.is_empty()
            || std::fs::read_to_string(&self.record)
                .ok()
                .and_then(|text| parse_record(&text))
                .is_some_and(|done| done >= self.newest())
    }

    /// Runs the steps that were not done yet and returns those that failed. Another process
    /// doing the same is waited for, and what it did is not done again.
    ///
    /// Where nothing was recorded, `is_new_install` says whether the application was never
    /// used here: then there is nothing to convert, and the newest step is recorded without
    /// a call. `call` makes the call of the hook `migrate` with the payload it is given, as
    /// `run`. Stopping that ends the waiting too; the steps then failed.
    pub fn run(
        &self,
        is_new_install: impl FnOnce() -> bool,
        data: &dyn MigrationData,
        run: &Run,
        call: impl FnOnce(&str) -> Result<String>,
    ) -> Vec<MigrationFailure> {
        if self.are_done() {
            return Vec::new();
        }
        let mut record = match LockedRecord::open(&self.record, run) {
            Ok(record) => record,
            Err(error) => return self.all_failed(self.steps, &error),
        };
        let recorded = match record.read() {
            Ok(recorded) => recorded,
            Err(error) => return self.all_failed(self.steps, &error),
        };
        if recorded.is_none() && is_new_install() {
            self.note(&mut record, self.newest());
            return Vec::new();
        }
        let done = recorded.unwrap_or(0);
        let first = self.steps.partition_point(|step| step.step <= done);
        let pending = &self.steps[first..];
        if pending.is_empty() {
            return Vec::new();
        }

        // The steps that can't be run, since what they ask for could not be read.
        let mut withheld = BTreeMap::new();
        let mut steps = Vec::new();
        for migration in pending {
            match data.given(migration) {
                Ok(data) => steps.push(RequestedStep {
                    step: migration.step,
                    data,
                }),
                Err(error) => {
                    withheld.insert(migration.step, error);
                }
            }
        }
        let answer = if steps.is_empty() {
            Ok(Answer { steps: Vec::new() })
        } else {
            self.ask(Request { steps }, call)
        };

        let answer = answer.map_err(|error| (format!("{error:#}"), FailureCause::of(&error)));
        let mut failures = Vec::new();
        // The last step before the first one that failed: the steps after that one are run
        // again with it.
        let mut last_done = done;
        for migration in pending {
            let mut cause = FailureCause::Error;
            let result = match (withheld.remove(&migration.step), &answer) {
                (Some(error), _) => Err(error),
                (None, Err((error, of_all))) => {
                    cause = *of_all;
                    Err(error.clone())
                }
                (None, Ok(answer)) => answer
                    .steps
                    .iter()
                    .find(|answered| answered.step == migration.step)
                    .ok_or_else(|| "the plugin does not have this step".to_owned())
                    .and_then(|answered| match (&answered.error, &answered.data) {
                        (Some(error), _) => Err(error.clone()),
                        (None, Some(taken)) => data.take(migration, taken.clone()),
                        (None, None) => Ok(()),
                    }),
            };
            match result {
                Ok(()) if failures.is_empty() => last_done = migration.step,
                Ok(()) => {}
                Err(error) => {
                    log::warn!(
                        "Migration {} of {} ({}) was not done; the settings show why",
                        migration.step,
                        self.id,
                        migration.part
                    );
                    failures.push(failure(migration, error, cause));
                }
            }
        }
        self.note(&mut record, last_done);
        failures
    }

    /// Makes the call for the steps of `request`.
    fn ask(&self, request: Request, call: impl FnOnce(&str) -> Result<String>) -> Result<Answer> {
        serde_json::to_string(&request)
            .map_err(anyhow::Error::from)
            .and_then(|payload| {
                let _private = PrivateFiles::new();
                call(&payload)
            })
            .and_then(|answer| {
                serde_json::from_str(&answer).context("can't read the plugin's answer")
            })
            .inspect_err(|error| {
                log::warn!("The migrations of {} could not run: {error:#}", self.id);
            })
    }

    fn note(&self, record: &mut LockedRecord, step: u32) {
        match record.write(step) {
            Ok(()) => log::info!("Migrations of {} done up to step {step}", self.id),
            // The steps are run again on the next start, and find nothing to do.
            Err(error) => log::warn!("Can't write {}: {error:#}", self.record.display()),
        }
    }

    fn all_failed(&self, steps: &[Migration], error: &anyhow::Error) -> Vec<MigrationFailure> {
        log::warn!("The migrations of {} could not run: {error:#}", self.id);
        steps
            .iter()
            .map(|migration| failure(migration, format!("{error:#}"), FailureCause::of(error)))
            .collect()
    }
}

fn failure(migration: &Migration, error: String, cause: FailureCause) -> MigrationFailure {
    MigrationFailure {
        step: migration.step,
        part: migration.part.clone(),
        error,
        cause,
    }
}

/// While it lives, the files and directories this process makes are its user's alone. A plugin
/// has no way to give a file permissions, and what it converts may have been private.
pub struct PrivateFiles {
    before: libc::mode_t,
    /// The mask is the whole process's: a second one would put back the mask of the first.
    _alone: MutexGuard<'static, ()>,
}

impl PrivateFiles {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        static ALONE: Mutex<()> = Mutex::new(());
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        Self {
            // SAFETY: umask only exchanges a number the process keeps, and can't fail.
            before: unsafe { libc::umask(0o077) },
            _alone: alone,
        }
    }
}

impl Drop for PrivateFiles {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { libc::umask(self.before) };
    }
}

#[cfg(test)]
#[path = "migrations_tests.rs"]
mod tests;
