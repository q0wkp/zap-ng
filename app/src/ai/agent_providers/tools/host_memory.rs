// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! `remember_for_ssh_host`: appends a note to the memory file of the SSH host the terminal
//! is connected to, when the user asks for it.
//!
//! Like `todowrite` it maps to no executor action: `chat_stream.rs` intercepts the call by
//! name and answers it with [`run`]. The tool is defined in every request, in an SSH
//! session or not, so that the tool definitions stay the same bytes through a
//! conversation; outside a session of a host with a memory the call is answered with an
//! error.

use anyhow::{Result, anyhow};
use serde::Deserialize;
use serde_json::{Value, json};
use warp_multi_agent_api as api;
use zap_ng_ssh_manager::profiles::{
    MEMORY_CONTEXT_LIMIT, MEMORY_NOTE_LIMIT, MemoryError, MemoryOwner, append_note,
};

use super::OpenAiTool;
use crate::ssh_profiles::memory::HostMemory;

pub const TOOL_NAME: &str = "remember_for_ssh_host";

#[derive(Debug, Deserialize)]
struct Args {
    note: String,
}

fn parameters() -> Value {
    json!({
        "type": "object",
        "properties": {
            "note": {
                "type": "string",
                "description": "What the user asked to remember about this host, as one short statement. No secrets."
            }
        },
        "required": ["note"],
        "additionalProperties": false
    })
}

fn from_args(_args: &str) -> Result<api::message::tool_call::Tool> {
    Err(anyhow!(
        "remember_for_ssh_host is answered by chat_stream; from_args is never called"
    ))
}

fn result_to_json(_result: &api::message::tool_call_result::Result) -> Option<Value> {
    None
}

pub static REMEMBER_FOR_SSH_HOST: OpenAiTool = OpenAiTool {
    name: TOOL_NAME,
    description: include_str!("../prompts/tool_descriptions/remember_for_ssh_host.md"),
    parameters,
    from_args,
    result_to_json,
};

/// An error result. Like every result of an intercepted tool it carries the mark by which
/// the controller sends it on to the model.
fn error(kind: &str, detail: String) -> Value {
    json!({
        "_byop_intercepted": true,
        "error": kind,
        "detail": detail,
        "tool": TOOL_NAME,
    })
}

/// Whether the detector that masks secrets in outbound requests finds one in `note`.
fn holds_detected_secret(note: &str) -> bool {
    let mut masked = note.to_owned();
    secret_redaction::redact_secrets(&mut masked);
    masked != note
}

/// Carries a call out: appends the note of `args` to the memory of `host`, the host the
/// terminal is in an SSH session of, and returns the result for the model.
pub fn run(args: &str, host: Option<&HostMemory>) -> Value {
    let args: Args = match serde_json::from_str(args) {
        Ok(args) => args,
        Err(error) => {
            return json!({
                "_byop_intercepted": true,
                "error": "invalid_arguments",
                "detail": error.to_string(),
                "tool": TOOL_NAME,
                "received_args": args,
                "hint": "Expected { note: string }.",
            });
        }
    };
    let Some(host) = host else {
        return error(
            "no_ssh_host",
            "This terminal is not in an SSH session of a host with a memory. Nothing was \
             written. Tell the user; do not retry."
                .to_owned(),
        );
    };
    if holds_detected_secret(&args.note) {
        return error(
            "secret_refused",
            "The note looks like it holds a secret. Secrets do not go into the memory. \
             Nothing was written."
                .to_owned(),
        );
    }
    // A host of ~/.ssh/config gets its directory with its first note; a profile's is there.
    let create_directory = matches!(host.owner, MemoryOwner::OpenSsh(_));
    match append_note(&host.path, &args.note, create_directory) {
        Ok(()) => json!({
            "_byop_intercepted": true,
            "status": "ok",
            "message": format!("Added to the memory of {}.", host.name),
        }),
        Err(MemoryError::Empty) => error("invalid_arguments", "The note is empty.".to_owned()),
        Err(MemoryError::TooLong) => error(
            "invalid_arguments",
            format!("The note is longer than {MEMORY_NOTE_LIMIT} bytes. Shorten it."),
        ),
        Err(MemoryError::PrivateKey) => error(
            "secret_refused",
            "The note holds a private key. Secrets do not go into the memory. Nothing was \
             written."
                .to_owned(),
        ),
        Err(MemoryError::Full) => error(
            "memory_full",
            format!(
                "The memory of {} would pass {MEMORY_CONTEXT_LIMIT} bytes. Nothing was \
                 written. Tell the user to shorten the memory file (Edit memory in the \
                 profile's menu).",
                host.name
            ),
        ),
        Err(error @ (MemoryError::NoDirectory | MemoryError::Write(_))) => {
            log::warn!("[byop] {TOOL_NAME}: {}: {error}", host.path.display());
            self::error(
                "write_failed",
                format!("The memory file could not be written: {error}. Tell the user."),
            )
        }
    }
}

#[cfg(test)]
#[path = "host_memory_tests.rs"]
mod tests;
