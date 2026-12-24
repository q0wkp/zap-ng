// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The memory of the host a terminal's SSH session is on: which file it is, and what it
//! holds, for ZapNG's own agent and for the editor the user opens it in.

use std::path::{Path, PathBuf};

use warp_core::SessionId;
use warpui::{AppContext, EntityId, SingletonEntity};
use zap_ng_ssh_manager::profiles::{
    MemoryOwner, NestedTarget, Profile, launched_memory_owner, nested_memory_owner, read_memory,
    typed_memory_owner,
};

use super::{SshProfiles, SshSessions};
use crate::ai::blocklist::hooks::HasSingletonModelExt as _;
use crate::terminal::TerminalModel;
use crate::terminal::model::session::{Sessions, SshHostOfShell};

/// The memory of the host a terminal is connected to, as it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostMemory {
    pub owner: MemoryOwner,
    /// What the user calls the host: the profile's name, or the alias of `~/.ssh/config`,
    /// with the directory of its memory where another host is called the same.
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

/// Whether `path` is the memory file of a stored profile or a host of `~/.ssh/config`, there
/// or not.
pub fn is_memory_file(path: &Path, ctx: &AppContext) -> bool {
    if !ctx.has_singleton_model::<SshProfiles>() {
        return false;
    }
    let profiles = SshProfiles::as_ref(ctx);
    let stored = profiles.document().profiles.iter();
    stored
        .chain(profiles.builtins())
        .any(|profile| memory_path_of_profile(profile, profiles).as_deref() == Some(path))
}

/// The host the shell a terminal's agent works in is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentHost {
    /// The one the terminal's tab is connected to, or this machine.
    OfTab,
    /// One reached from there: where each `ssh` typed on a host on the way leads, the last one
    /// to the agent's. `None` stands for one that did not report it.
    Further(Vec<Option<NestedTarget>>),
    /// It cannot be told.
    Unknown,
}

impl AgentHost {
    /// The host of the shell `active`, the one that has the terminal of `model`.
    pub fn of_terminal(
        model: &TerminalModel,
        sessions: &Sessions,
        active: Option<SessionId>,
    ) -> Self {
        // A shell an `ssh` has just logged in to has the terminal before it is at its prompt.
        let live = model.live_ssh_sessions();
        let starting = live.innermost().filter(|login| {
            active.is_none_or(|active| !sessions.sessions_around(active).contains(login))
        });
        if let Some(login) = starting {
            let is_first = live
                .spawning_session_of(login)
                .and_then(|id| sessions.get(id))
                .is_some_and(|session| session.is_local());
            let is_known =
                active.is_none_or(|active| active == login || sessions.get(active).is_some());
            return if is_first && is_known {
                Self::OfTab
            } else {
                Self::Unknown
            };
        }
        let Some(active) = active else {
            return Self::OfTab;
        };
        // An `ssh` that runs in the shell of a host: it leads on to a host without a shell
        // ZapNG knows.
        let block = model.block_list().active_block();
        if block.is_active_and_long_running()
            && sessions
                .get(block.session_id().unwrap_or(active))
                .is_some_and(|shell| {
                    !shell.is_local() && shell.runs_ssh(&block.command_to_string())
                })
        {
            return Self::Unknown;
        }
        match sessions.ssh_host_of(active) {
            // The terminal has left it, though no prompt has said so yet.
            SshHostOfShell::Further(login) if !live.is_live(login) => Self::Unknown,
            _ => Self::of_shell(sessions, active),
        }
    }

    fn of_shell(sessions: &Sessions, shell: SessionId) -> Self {
        let mut targets = vec![];
        let mut next = Some(shell);
        while let Some(shell) = next {
            match sessions.ssh_host_of(shell) {
                SshHostOfShell::First => break,
                SshHostOfShell::Unknown if targets.is_empty() => return Self::Unknown,
                // The host the ssh was typed on is not known, the one it leads to can be.
                SshHostOfShell::Unknown => {
                    targets.push(None);
                    break;
                }
                SshHostOfShell::Further(login) => {
                    targets.push(sessions.ssh_target_of(login).map(|target| NestedTarget {
                        host: target.host,
                        port: target.port,
                        user: Some(target.user).filter(|user| !user.is_empty()),
                        is_direct: target.is_direct,
                    }));
                    next = sessions
                        .get(login)
                        .and_then(|login| login.spawning_session_id());
                }
            }
        }
        if targets.is_empty() {
            return Self::OfTab;
        }
        targets.reverse();
        Self::Further(targets)
    }
}

/// The memory of `host`, the one the agent of the terminal `id` works on, read now. `None`
/// outside a running SSH session, and on a host that has no memory: a quick connect, an `ssh`
/// typed by hand that fits no profile or several, a further host that cannot be told.
pub fn host_memory_for_terminal(
    id: EntityId,
    host: &AgentHost,
    ctx: &AppContext,
) -> Option<HostMemory> {
    // Some tests build requests without the SSH models.
    if !ctx.has_singleton_model::<SshSessions>() || !ctx.has_singleton_model::<SshProfiles>() {
        return None;
    }
    let sessions = SshSessions::as_ref(ctx);
    let session = sessions
        .session(id)
        .filter(|session| session.is_running())?;
    let profiles = SshProfiles::as_ref(ctx);
    let env = |name: &str| std::env::var(name).ok();
    let of_tab = || match session.typed_ssh() {
        Some(typed) => typed_memory_owner(profiles.document(), profiles.builtins(), typed, env),
        None => launched_memory_owner(&sessions.profile(id, ctx)?),
    };
    let owner = match host {
        AgentHost::OfTab => of_tab(),
        AgentHost::Further(targets) => targets.iter().fold(of_tab(), |typed_on, target| {
            nested_memory_owner(
                profiles.document(),
                profiles.builtins(),
                target.as_ref()?,
                typed_on.as_ref(),
                env,
            )
        }),
        AgentHost::Unknown => None,
    }?;
    let path = profiles.memory_path(&owner)?;
    let name = host_name(&owner, &path, profiles)?;
    let text = read_memory(&path);
    Some(HostMemory {
        owner,
        name,
        path,
        text,
    })
}

/// What the host of `owner` is called. The names of two hosts always differ, so that the
/// agent is told when the terminal goes from one to the other.
fn host_name(owner: &MemoryOwner, path: &Path, profiles: &SshProfiles) -> Option<String> {
    let name = match owner {
        MemoryOwner::Profile(id) => &profiles.find(id)?.name,
        MemoryOwner::OpenSsh(alias) => alias,
    };
    let stored = profiles.document().profiles.iter().map(|other| &other.name);
    let aliases = profiles
        .builtins()
        .iter()
        .filter_map(|other| other.openssh_alias.as_ref());
    if stored.chain(aliases).filter(|other| *other == name).count() < 2 {
        return Some(name.clone());
    }
    let directory = path.parent()?;
    let kind = directory.parent()?.file_name()?.to_string_lossy();
    let directory = directory.file_name()?.to_string_lossy();
    Some(format!("{name} ({kind}/{directory})"))
}

#[cfg(test)]
#[path = "memory_tests.rs"]
mod tests;
