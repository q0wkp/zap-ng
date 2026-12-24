// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The command deny list: commands the agent is never allowed to run.
//!
//! In this code it is the "blacklist", since "denylist" is Warp's name for the command ask list,
//! which only makes the agent ask first: such a command runs once the user approves it, and
//! auto-approve can skip the question. The deny list refuses. A command on it is turned down
//! before any permission, hook or approval is looked at, so no mode, allow list or button can
//! let it through. It governs the agent alone: what the user types in the terminal is not
//! checked.
//!
//! Each entry is a regular expression that must match a whole command. A command line is taken
//! apart first (pipelines, `&&`, `||`, `;`, newlines and subshells), so that every command in it
//! is checked, and each command is also read without the wrappers in front of it (`sudo`, `env`
//! and the like) and in a plain spelling: see [`super::command_forms`]. It reads the command line
//! only. What a script, an alias, `sh -c '...'` or `eval` runs is not seen: the list guards
//! against mistakes and is not a sandbox.
//!
//! The user can allow an entry in a sandbox. It then refuses nothing in a run started with
//! `--sandboxed`, and everything it matches anywhere else.

use std::borrow::Cow;
use std::sync::LazyLock;

use ai::agent::action::AIAgentActionType;
use ai::agent::action_result::{AIAgentActionResultType, RequestCommandOutputResult};
use cloud_object_models::AgentModeCommandExecutionPredicate;
use settings::Setting as _;
use warp_core::execution_mode::AppExecutionMode;
use warp_core::ui::appearance::Appearance;
use warp_core::ui::theme::color::internal_colors;
use warp_errors::report_if_error;
use warp_util::path::{EscapeChar, ShellFamily};
use warpui::elements::{Container, Element, Text};
use warpui::{AppContext, ModelContext, ModelHandle, SingletonEntity};

use super::action_model::AIActionStatus;
use super::command_forms;
use crate::ai::agent::AIAgentAction;
use crate::settings::AISettings;
use crate::terminal::model::session::active_session::ActiveSession;

/// The reason carried by the result of a write to a running command that was blocked.
pub const BLOCKED_INPUT_REASON: &str =
    "Blocked by the user's command deny list. Do not attempt it by another route.";

/// What ZapNG's own agent gets as the result of a blocked write to a running command. A blocked
/// command's result has the same status, with the command beside it; the `tool_declined` section
/// of the system prompt says what to do about it.
pub const BLOCKED_INPUT_TOOL_RESULT: &str = r#"{"status":"permission_denied"}"#;

/// The entries the deny list ships with. The user can delete them like any other. They are written
/// for the plain spelling of a command, so they need not allow for quotes, wrappers or paths.
const SHIPPED_PATTERNS: [&str; 6] = [
    // `rm -rf /`
    r"rm (.* )?/+( .*)?",
    // `rm -rf /*`
    r"rm (.* )?/+\*( .*)?",
    // `rm -rf ~` and `rm -rf ~/*`
    r"rm (.* )?(~|\$HOME)(/*|/+\*)( .*)?",
    r"mkfs(\.\S+)?( .*)?",
    // `dd` writing to a disk.
    r"dd (.* )?of=/dev/(sd|hd|vd|xvd|nvme|mmcblk|r?disk)\S*( .*)?",
    // The fork bomb, `:(){ :|:& };:`.
    r":\(\)\{:\|:&\}",
];

/// [`SHIPPED_PATTERNS`] as entries, the default of the deny list's setting.
pub static SHIPPED_BLACKLIST: LazyLock<Vec<AgentModeCommandExecutionPredicate>> =
    LazyLock::new(|| {
        SHIPPED_PATTERNS
            .iter()
            .map(|pattern| {
                AgentModeCommandExecutionPredicate::new_regex(pattern)
                    .expect("a shipped entry is a valid regular expression")
            })
            .collect()
    });

/// Whether `command`, or any command it is composed of, matches an entry of `blacklist`.
pub fn matches(
    blacklist: &[AgentModeCommandExecutionPredicate],
    command: &str,
    escape_char: EscapeChar,
) -> bool {
    if blacklist.is_empty() {
        return false;
    }
    let joined = join_continued_lines(command, escape_char);
    command_forms::commands_in(&joined, escape_char)
        .iter()
        .any(|command| blacklist.iter().any(|entry| entry.matches(command)))
}

/// `command` with its continued lines joined as the shell joins them: the escape character and
/// the line break after it go, so `rm -r\` + `f /` is `rm -rf /`. Blanks on either side of the
/// join become one space, so that an entry written with single spaces matches a command
/// continued after a space.
fn join_continued_lines(command: &str, escape_char: EscapeChar) -> String {
    let continuation = match escape_char {
        EscapeChar::Backslash => "\\\n",
        EscapeChar::Backtick => "`\n",
    };
    let mut pieces = command.split(continuation);
    let mut joined = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        let before = joined.trim_end_matches([' ', '\t']).len();
        let after = piece.trim_start_matches([' ', '\t']);
        let had_blank = before < joined.len() || after.len() < piece.len();
        joined.truncate(before);
        if had_blank {
            joined.push(' ');
        }
        joined.push_str(after);
    }
    joined
}

/// Whether text written to a running command holds a line that matches `blacklist`: a shell or
/// a REPL running in that command would execute the line. Text sent in pieces is not put
/// together.
pub fn input_matches(
    blacklist: &[AgentModeCommandExecutionPredicate],
    input: &[u8],
    escape_char: EscapeChar,
) -> bool {
    if blacklist.is_empty() {
        return false;
    }
    String::from_utf8_lossy(input)
        .split(['\n', '\r'])
        .filter(|line| !line.trim().is_empty())
        .any(|line| matches(blacklist, line, escape_char))
}

/// The entries of the user's blacklist that apply to this run. A command is refused when any of
/// them matches it, so in a sandbox it runs only if every entry it matches is allowed there.
fn applicable(ctx: &AppContext) -> Cow<'_, [AgentModeCommandExecutionPredicate]> {
    let settings = AISettings::as_ref(ctx);
    let blacklist = settings.agent_command_blacklist.value();
    let allowed = settings.agent_command_blacklist_allowed_in_sandbox.value();
    if allowed.is_empty() || !AppExecutionMode::as_ref(ctx).is_sandboxed() {
        return Cow::Borrowed(blacklist);
    }
    blacklist
        .iter()
        .filter(|entry| !allowed.contains(entry))
        .cloned()
        .collect()
}

/// Whether the user's blacklist forbids the agent to run `command`.
pub fn is_blacklisted(command: &str, escape_char: EscapeChar, ctx: &AppContext) -> bool {
    matches(&applicable(ctx), command, escape_char)
}

/// Adds the regular expression `pattern` to the user's blacklist.
pub fn add(pattern: &str, ctx: &mut AppContext) {
    let entry = match AgentModeCommandExecutionPredicate::new_regex(pattern) {
        Ok(entry) => entry,
        Err(e) => {
            log::warn!("Not a regular expression for the command deny list: {e}");
            return;
        }
    };
    AISettings::handle(ctx).update(ctx, |settings, ctx| {
        let mut blacklist = settings.agent_command_blacklist.value().clone();
        if !blacklist.contains(&entry) {
            // The option of an entry of this pattern that was deleted in the file is no answer
            // for the new one.
            set_allowed_in_sandbox(settings, &entry, false, ctx);
            blacklist.push(entry);
            report_if_error!(settings.agent_command_blacklist.set_value(blacklist, ctx));
        }
    });
}

/// Removes `entry`, and its option, from the user's blacklist.
pub fn remove(entry: &AgentModeCommandExecutionPredicate, ctx: &mut AppContext) {
    AISettings::handle(ctx).update(ctx, |settings, ctx| {
        set_allowed_in_sandbox(settings, entry, false, ctx);
        let mut blacklist = settings.agent_command_blacklist.value().clone();
        blacklist.retain(|existing| existing != entry);
        report_if_error!(settings.agent_command_blacklist.set_value(blacklist, ctx));
    });
}

/// Whether the user allowed `entry` of the blacklist in a sandbox.
pub fn is_allowed_in_sandbox(entry: &AgentModeCommandExecutionPredicate, ctx: &AppContext) -> bool {
    AISettings::as_ref(ctx)
        .agent_command_blacklist_allowed_in_sandbox
        .contains(entry)
}

/// Allows `entry` of the user's blacklist in a sandbox, or no longer does.
pub fn toggle_allowed_in_sandbox(entry: &AgentModeCommandExecutionPredicate, ctx: &mut AppContext) {
    let allow = !is_allowed_in_sandbox(entry, ctx);
    AISettings::handle(ctx).update(ctx, |settings, ctx| {
        set_allowed_in_sandbox(settings, entry, allow, ctx);
    });
}

fn set_allowed_in_sandbox(
    settings: &mut AISettings,
    entry: &AgentModeCommandExecutionPredicate,
    allow: bool,
    ctx: &mut ModelContext<AISettings>,
) {
    let setting = &mut settings.agent_command_blacklist_allowed_in_sandbox;
    if setting.contains(entry) == allow {
        return;
    }
    let mut allowed = setting.value().clone();
    if allow {
        allowed.push(entry.clone());
    } else {
        allowed.retain(|existing| existing != entry);
    }
    report_if_error!(setting.set_value(allowed, ctx));
}

/// The result `action` ends with when the blacklist forbids it, and `None` when it may go on to
/// the permission checks. Without a known shell the command is read as a POSIX shell's.
pub fn blocked_result(
    action: &AIAgentAction,
    active_session: &ModelHandle<ActiveSession>,
    ctx: &AppContext,
) -> Option<AIAgentActionResultType> {
    let blacklist = applicable(ctx);
    if blacklist.is_empty() {
        return None;
    }
    let escape_char = active_session
        .as_ref(ctx)
        .shell_type(ctx)
        .map(|shell| ShellFamily::from(shell).escape_char())
        .unwrap_or(EscapeChar::Backslash);
    match &action.action {
        AIAgentActionType::RequestCommandOutput { command, .. } => {
            matches(&blacklist, command, escape_char).then(|| {
                AIAgentActionResultType::RequestCommandOutput(
                    RequestCommandOutputResult::Denylisted {
                        command: command.clone(),
                    },
                )
            })
        }
        AIAgentActionType::WriteToLongRunningShellCommand { input, .. } => {
            input_matches(&blacklist, input, escape_char).then(|| {
                AIAgentActionResultType::DeniedByHook {
                    reason: BLOCKED_INPUT_REASON.to_owned(),
                }
            })
        }
        _ => None,
    }
}

/// Whether `result` is the one [`blocked_result`] gives a blocked write to a running command.
pub fn is_blocked_input_result(result: &AIAgentActionResultType) -> bool {
    matches!(result, AIAgentActionResultType::DeniedByHook { reason } if reason == BLOCKED_INPUT_REASON)
}

/// The line a command's card shows under its header when the command was blocked.
pub fn render_blocked_notice(
    status: Option<&AIActionStatus>,
    appearance: &Appearance,
) -> Option<Box<dyn Element>> {
    let result = status?.finished_result()?;
    if !matches!(
        result.result,
        AIAgentActionResultType::RequestCommandOutput(
            RequestCommandOutputResult::Denylisted { .. }
        )
    ) {
        return None;
    }
    let theme = appearance.theme();
    Some(
        Container::new(
            Text::new(
                crate::t!("ai-requested-command-blacklisted"),
                appearance.ui_font_family(),
                appearance.ui_font_body(),
            )
            .with_color(internal_colors::text_sub(theme, theme.surface_1()))
            .finish(),
        )
        .with_horizontal_padding(16.)
        .with_vertical_padding(8.)
        .finish(),
    )
}

#[cfg(test)]
#[path = "command_blacklist_tests.rs"]
mod tests;
