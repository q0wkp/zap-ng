// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The memory of the host a terminal's SSH session is on: which file it is, and what it
//! holds, for ZapNG's own agent and for the editor the user opens it in.

use std::path::PathBuf;

use warpui::{AppContext, EntityId, SingletonEntity};
use zap_ng_ssh_manager::profiles::{
    MemoryOwner, Profile, ensure_memory_file, launched_memory_owner, read_memory,
    typed_memory_owner,
};

use super::{SshProfiles, SshSessions};
use crate::ai::blocklist::hooks::HasSingletonModelExt as _;

/// The memory of the host a terminal is connected to, as it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostMemory {
    pub owner: MemoryOwner,
    /// What the user calls the host: the profile's name, or the alias of `~/.ssh/config`.
    pub name: String,
    /// The memory file, which is there or not.
    pub path: PathBuf,
    /// The file's text; empty when there is no file.
    pub text: String,
}

/// The memory file of `profile`, a stored profile or a host of `~/.ssh/config`; `None` for
/// what has none (the template, a quick connect).
pub fn memory_path_of_profile(profile: &Profile, profiles: &SshProfiles) -> Option<PathBuf> {
    profiles.memory_path(&launched_memory_owner(profile)?)
}

/// The memory file of `profile`, made empty when it is not there, for an editor to open.
pub fn memory_file_to_edit(profile: &Profile, profiles: &SshProfiles) -> Option<PathBuf> {
    let path = memory_path_of_profile(profile, profiles)?;
    ensure_memory_file(&path)
        .inspect_err(|error| log::warn!("ssh profiles: could not make a memory file: {error}"))
        .ok()?;
    Some(path)
}

/// The memory of the host the terminal `id` is in an SSH session of, read now. `None`
/// outside a running SSH session, and in one whose host has no memory: a quick connect, an
/// `ssh` typed by hand that fits no profile or several.
pub fn host_memory_for_terminal(id: EntityId, ctx: &AppContext) -> Option<HostMemory> {
    // Some tests build requests without the SSH models.
    if !ctx.has_singleton_model::<SshSessions>() || !ctx.has_singleton_model::<SshProfiles>() {
        return None;
    }
    let sessions = SshSessions::as_ref(ctx);
    let session = sessions
        .session(id)
        .filter(|session| session.is_running())?;
    let profiles = SshProfiles::as_ref(ctx);
    let owner = match session.typed_ssh() {
        Some(typed) => {
            typed_memory_owner(profiles.document(), profiles.builtins(), typed, |name| {
                std::env::var(name).ok()
            })
        }
        None => launched_memory_owner(&sessions.profile(id, ctx)?),
    }?;
    let name = match &owner {
        MemoryOwner::Profile(id) => profiles.find(id)?.name.clone(),
        MemoryOwner::OpenSsh(alias) => alias.clone(),
    };
    let path = profiles.memory_path(&owner)?;
    let text = read_memory(&path);
    Some(HostMemory {
        owner,
        name,
        path,
        text,
    })
}
