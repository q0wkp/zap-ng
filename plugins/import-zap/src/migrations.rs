// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The hook `migrate`: the steps that turn configuration an earlier ZapNG wrote into the form
//! ZapNG reads now.
//!
//! A step keeps its number for good, and `plugin.toml` lists the same steps. A step finds the
//! old form by itself and succeeds when there is none, since it is run again after an import
//! and whenever a step before it failed. It leaves either the old form or the new one, whole,
//! wherever it is stopped.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::progress::Progress;

pub struct Step {
    pub number: u32,
    /// The part of the configuration it converts, as `plugin.toml` names it.
    pub part: &'static str,
    pub run: fn(&mut Work) -> Result<(), String>,
}

/// A configuration file the host reads and writes for the plugin, since it may be a link to a
/// file the plugin does not reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigFile {
    /// ZapNG's `settings.toml`.
    Settings,
    /// ZapNG's `zap-ng.toml`.
    ZapNg,
    /// ZapNG's `ssh-profiles.toml`, which is only read.
    SshProfiles,
    /// ZapNG's `ssh/manager.toml`.
    SshManager,
    /// Zap's `settings.toml`, which is only read.
    ImportedSettings,
}

/// The configuration files. An error names the file it is about.
pub trait ConfigFiles {
    /// The text of `file`; `None` where there is no such file.
    fn read(&self, file: ConfigFile) -> Result<Option<String>, String>;
    /// Gives the files these texts, in this order, or changes none where one can't be written.
    fn replace(&self, files: &[(ConfigFile, String)]) -> Result<(), String>;
    /// Has a stop the user asks for wait until the files changed together are all changed.
    fn hold_stop(&self, _held: bool) {}
}

/// The computer the steps run on, as the host shows it.
pub struct Machine<'a> {
    /// The home directory, which holds the directories `plugin.toml` asks for.
    pub home: &'a Path,
    /// The plugin's own directory, which holds what it keeps between calls.
    pub work_dir: &'a Path,
    /// The user's login name; empty where nothing says it.
    pub user: &'a str,
    pub config_files: &'a dyn ConfigFiles,
    /// Where the steps say how far they are.
    pub progress: &'a Progress<'a>,
    /// Copies the secret saved for an SSH host under a key of another application's keychain
    /// service to ZapNG's, and says whether there was one.
    pub copy_ssh_secret: &'a dyn Fn(&str, &str) -> Result<bool, String>,
    /// Copies the passphrase saved for an SSH host's id in another application's keychain
    /// service to where ZapNG keeps that of the private key at a path, unless there is one,
    /// and says whether there is one now.
    pub copy_ssh_passphrase: &'a dyn Fn(&str, &str, &str) -> Result<bool, String>,
    /// Deletes the passphrases earlier versions of ZapNG kept under these ids of SSH profiles
    /// and shared credentials.
    pub delete_ssh_passphrases: &'a dyn Fn(&[String]) -> Result<(), String>,
}

/// A row of a table of ZapNG's database: its values by column, and its `rowid`. A column that
/// the table did not have yet in the version that made it is missing.
pub type Row = Map<String, Value>;

/// A value to change in a row the step was given.
#[derive(Debug, PartialEq, Serialize)]
pub struct Change {
    pub table: &'static str,
    pub rowid: i64,
    pub column: &'static str,
    /// The value the step was given. Where the row holds another by now, nothing is changed
    /// and the step fails.
    pub from: Value,
    pub to: Value,
}

/// What a step works on.
pub struct Work<'a> {
    pub machine: &'a Machine<'a>,
    /// The rows of the tables that `plugin.toml` lists for the step, by table. One the
    /// database does not have is missing.
    pub tables: BTreeMap<String, Vec<Row>>,
    /// What ZapNG is to change in those rows, all at once, after a step that went through.
    pub changes: Vec<Change>,
    /// How much was done of all the steps when this one began.
    pub begun_at: u64,
}

/// What a step counts for in the progress; how long one takes is not known before.
pub(crate) const STEP_SIZE: u64 = 10_000;

impl Work<'_> {
    /// Says that the step is through with `done` of its `parts`.
    pub fn reach(&self, done: usize, parts: usize) {
        let done = STEP_SIZE * done as u64 / parts.max(1) as u64;
        self.machine.progress.reach(self.begun_at + done);
    }

    /// The rows of `table`; none where the database has no such table.
    pub fn rows(&self, table: &str) -> &[Row] {
        self.tables.get(table).map_or(&[], Vec::as_slice)
    }
}

/// Every step there is, oldest first.
pub const STEPS: &[Step] = &[
    Step {
        number: 1,
        part: "ssh",
        run: crate::ssh_profiles::split_single_file,
    },
    Step {
        number: 2,
        part: "ssh",
        run: crate::ssh_hosts::add_database_hosts,
    },
    Step {
        number: 3,
        part: "left-panel",
        run: crate::left_panel::rename_zap_tab,
    },
    Step {
        number: 4,
        part: "command-permissions",
        run: crate::command_lists::make_lists_global,
    },
    Step {
        number: 5,
        part: "ssh-passphrases",
        run: crate::ssh_passphrases::delete_those_under_ids,
    },
];

/// The payload of the hook: the steps to run, in order.
#[derive(Deserialize)]
struct Request {
    steps: Vec<RequestedStep>,
}

#[derive(Deserialize)]
struct RequestedStep {
    step: u32,
    #[serde(default)]
    data: Given,
}

#[derive(Default, Deserialize)]
struct Given {
    #[serde(default)]
    tables: BTreeMap<String, Vec<Row>>,
}

/// How each step went.
#[derive(Serialize)]
struct Answer {
    steps: Vec<AnsweredStep>,
}

#[derive(Serialize)]
struct AnsweredStep {
    step: u32,
    /// Why the step was not done, for the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<Changes>,
}

#[derive(Serialize)]
struct Changes {
    changes: Vec<Change>,
}

/// Runs the steps `payload` asks for on `machine`. A step that fails does not
/// keep the ones after it from running.
pub fn migrate(machine: &Machine, payload: &str) -> Result<String, String> {
    run_steps(STEPS, machine, payload)
}

fn run_steps(steps: &[Step], machine: &Machine, payload: &str) -> Result<String, String> {
    let request: Request = serde_json::from_str(payload).map_err(|error| error.to_string())?;
    let progress = machine.progress;
    progress.plan(STEP_SIZE * request.steps.len() as u64);
    let steps = (0..)
        .step_by(STEP_SIZE as usize)
        .zip(request.steps)
        .map(|(begun_at, requested)| {
            let mut work = Work {
                machine,
                tables: requested.data.tables,
                changes: Vec::new(),
                begun_at,
            };
            let result = match steps.iter().find(|step| step.number == requested.step) {
                Some(step) => {
                    progress.begin(step.part);
                    (step.run)(&mut work)
                }
                None => Err(format!("there is no migration {}", requested.step)),
            };
            work.reach(1, 1);
            AnsweredStep {
                step: requested.step,
                data: (result.is_ok() && !work.changes.is_empty()).then_some(Changes {
                    changes: work.changes,
                }),
                error: result.err(),
            }
        })
        .collect();
    serde_json::to_string(&Answer { steps }).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "migrations_tests.rs"]
mod tests;
