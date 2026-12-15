// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

use std::borrow::Cow;

use itertools::Itertools;
use warp_util::path::ShellFamily;
use warpui::clipboard::ClipboardContent;

/// Returns a string representation of the ClipboardContent with any paths properly escaped if there is a known shell. If not, do not escape the paths.
pub fn clipboard_content_with_escaped_paths(
    mut content: ClipboardContent,
    shell_family: Option<ShellFamily>,
    replace_newlines_with_spaces: bool,
) -> String {
    if replace_newlines_with_spaces {
        content = ClipboardContent {
            plain_text: content.plain_text.replace("\n", " ").to_string(),
            ..content
        }
    }
    match content.paths {
        Some(paths) => paths
            .iter()
            .map(|path| match shell_family {
                Some(shell_family) => shell_family.escape(path),
                None => Cow::Borrowed(path.as_ref()),
            })
            .join(" "),
        None => content.plain_text,
    }
}

/// Whether a paste into a CLI agent leaves the clipboard to the agent, which reads an image from
/// it itself: only when the clipboard holds an image and no text or paths. Content copied from a
/// spreadsheet or a web page often carries both, and the text is what was meant.
pub fn cli_agent_reads_clipboard_image(content: &ClipboardContent) -> bool {
    content.has_image_data()
        && content.paths.as_ref().is_none_or(|paths| paths.is_empty())
        && content.plain_text.trim().is_empty()
}

#[cfg(test)]
#[path = "clipboard_tests.rs"]
mod tests;
