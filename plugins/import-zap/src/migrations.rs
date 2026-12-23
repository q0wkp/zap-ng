// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The hook `migrate`: the steps that turn configuration an earlier ZapNG wrote into the form
//! ZapNG reads now.
//!
//! A step keeps its number for good, and `plugin.toml` lists the same steps. A step finds the
//! old form by itself and succeeds when there is none, since it is run again after an import
//! and whenever a step before it failed. It leaves either the old form or the new one, whole,
//! wherever it is stopped.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub struct Step {
    pub number: u32,
    /// The part of the configuration it converts, as `plugin.toml` names it.
    pub part: &'static str,
    pub run: fn(&mut Work) -> Result<(), String>,
}

/// What a step works on.
pub struct Work<'a> {
    /// The home directory, which holds the directories `plugin.toml` asks for.
    pub home: &'a Path,
    /// What the application gave the step besides the files.
    pub data: Option<Value>,
    /// What the application is to take back from the step.
    pub answer: Option<Value>,
}

/// Every step there is, oldest first.
pub const STEPS: &[Step] = &[Step {
    number: 1,
    part: "ssh",
    run: crate::ssh_profiles::split_single_file,
}];

/// The payload of the hook: the steps to run, in order.
#[derive(Deserialize)]
struct Request {
    steps: Vec<RequestedStep>,
}

#[derive(Deserialize)]
struct RequestedStep {
    step: u32,
    #[serde(default)]
    data: Option<Value>,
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
    data: Option<Value>,
}

/// Runs the steps `payload` asks for on the files under `home`. A step that fails does not
/// keep the ones after it from running.
pub fn migrate(home: &Path, payload: &str) -> Result<String, String> {
    run_steps(STEPS, home, payload)
}

fn run_steps(steps: &[Step], home: &Path, payload: &str) -> Result<String, String> {
    let request: Request = serde_json::from_str(payload).map_err(|error| error.to_string())?;
    let steps = request
        .steps
        .into_iter()
        .map(|requested| {
            let mut work = Work {
                home,
                data: requested.data,
                answer: None,
            };
            let result = match steps.iter().find(|step| step.number == requested.step) {
                Some(step) => (step.run)(&mut work),
                None => Err(format!("there is no migration {}", requested.step)),
            };
            AnsweredStep {
                step: requested.step,
                data: result.is_ok().then_some(work.answer).flatten(),
                error: result.err(),
            }
        })
        .collect();
    serde_json::to_string(&Answer { steps }).map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "migrations_tests.rs"]
mod tests;
