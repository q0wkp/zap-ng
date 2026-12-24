// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The command allow list and the command ask list, one of each for every profile.
//!
//! The allow list is Warp's command allowlist, the ask list Warp's command denylist. Warp keeps a
//! pair of them in each execution profile; here they are settings, and what a profile stores in
//! those two fields is not read. A profile that is new, imported or synced therefore adds nothing
//! to them.

use cloud_object_models::AgentModeCommandExecutionPredicate;
use settings::Setting as _;
use warp_core::execution_mode::AppExecutionMode;
use warp_errors::report_if_error;
use warpui::{AppContext, SingletonEntity};

use crate::ai::execution_profiles::ExecutionProfileId;
use crate::ai::execution_profiles::profiles::AIExecutionProfilesModel;
use crate::settings::AISettings;

type Entries = Vec<AgentModeCommandExecutionPredicate>;

/// One of the two lists that decide whether a command runs without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandList {
    Allow,
    Ask,
}

impl CommandList {
    fn value(self, settings: &AISettings) -> &Entries {
        match self {
            Self::Allow => settings.agent_command_allowlist.value(),
            Self::Ask => settings.agent_command_denylist.value(),
        }
    }
}

/// The entries of `list` that apply under the profile `profile_id`: the same for every profile.
///
/// The exception is the ask list of a sandboxed run that names no profile. Nobody can answer
/// there, so the list would refuse what it holds, and it is empty: the sandbox contains what a
/// command does.
pub fn entries(list: CommandList, profile_id: &ExecutionProfileId, app: &AppContext) -> Entries {
    let is_unattended_sandbox = || {
        AppExecutionMode::as_ref(app).is_sandboxed()
            && AIExecutionProfilesModel::as_ref(app).default_profile_id() == *profile_id
    };
    if cfg!(feature = "agent_mode_evals") || (list == CommandList::Ask && is_unattended_sandbox()) {
        return Entries::new();
    }
    list.value(AISettings::as_ref(app)).clone()
}

/// Adds `entry` to `list`, unless it is there.
pub fn add(list: CommandList, entry: AgentModeCommandExecutionPredicate, ctx: &mut AppContext) {
    edit(list, ctx, |entries| {
        if !entries.contains(&entry) {
            entries.push(entry);
        }
    });
}

/// Removes `entry` from `list`.
pub fn remove(list: CommandList, entry: &AgentModeCommandExecutionPredicate, ctx: &mut AppContext) {
    edit(list, ctx, |entries| {
        entries.retain(|existing| existing != entry);
    });
}

fn edit(list: CommandList, ctx: &mut AppContext, change: impl FnOnce(&mut Entries)) {
    AISettings::handle(ctx).update(ctx, |settings, ctx| {
        let mut entries = list.value(settings).clone();
        change(&mut entries);
        if entries == *list.value(settings) {
            return;
        }
        report_if_error!(match list {
            CommandList::Allow => settings.agent_command_allowlist.set_value(entries, ctx),
            CommandList::Ask => settings.agent_command_denylist.set_value(entries, ctx),
        });
    });
}

#[cfg(test)]
#[path = "command_lists_tests.rs"]
mod tests;
