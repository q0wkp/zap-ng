// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! The alias preview: the command line with each alias in a command position replaced by its
//! value, shown in a line of its own under the command (`ll` over `= ls -alF`) while the command
//! is typed and in its block once it ran. The command itself is left as typed.

use warp_completer::meta::HasSpan;
use warp_completer::parsers::simple::all_parsed_commands;

use crate::terminal::alias::is_expandable_alias;
use crate::terminal::model::session::Session;

/// Returns `source` with every alias (or fish abbreviation) at the start of a command replaced by
/// its value, one level deep as Warp's expansion does, or `None` when nothing in it expands.
/// Aliases whose value starts with themselves (`ls` for `ls -G`) are left alone, since the shell
/// would only add options to the same command.
pub fn expand_command_aliases(source: &str, session: &Session) -> Option<String> {
    let mut replacements = Vec::new();
    for command in all_parsed_commands(source, session.shell_family().escape_char()) {
        let Some(first) = command.parts.first() else {
            continue;
        };
        let value = session
            .abbreviation_value(&first.item)
            .or_else(|| session.alias_value(&first.item));
        let Some(value) = value else { continue };
        if !is_expandable_alias(&first.item, value) {
            continue;
        }
        let span = first.span();
        if source.is_char_boundary(span.start()) && source.is_char_boundary(span.end()) {
            replacements.push((span.start()..span.end(), value.to_owned()));
        }
    }
    if replacements.is_empty() {
        return None;
    }
    let mut expanded = source.to_owned();
    for (range, value) in replacements.into_iter().rev() {
        expanded.replace_range(range, &value);
    }
    Some(expanded)
}

#[cfg(test)]
#[path = "alias_preview_tests.rs"]
mod tests;
