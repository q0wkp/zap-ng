// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

pub mod accept_autosuggestion_keybinding_view;
pub mod autosuggestion_ignore_view;
mod soft_wrap;
mod view;

use std::cmp;
use std::ops::Range;

/// Consumers of the editor should only interface with the view.
/// They should _not_ be able to interface with the internal
/// details of the editor (e.g. the [`Buffer`]).
pub use view::*;
use warpui::AppContext;
pub use warpui::text::point::Point;

pub fn init(app: &mut AppContext) {
    warp_editor::localization::set_localizer(rich_text_editor_text);
    view::init(app);
}

/// The text the rich text editor crate shows, in the user's language.
fn rich_text_editor_text(key: &str, count: Option<usize>) -> Option<String> {
    let count = count.unwrap_or_default();
    Some(match key {
        "image-too-large" => crate::t!("editor-rich-image-too-large"),
        "embed-not-found" => crate::t!("editor-rich-embed-not-found"),
        "unmodified-lines" => crate::t!("editor-rich-unmodified-lines", count = count),
        "expand-all-lines" => crate::t!("editor-rich-expand-all-lines"),
        "mermaid-rendering" => crate::t!("editor-rich-mermaid-rendering"),
        "mermaid-syntax-error" => crate::t!("editor-rich-mermaid-syntax-error"),
        "mermaid-failed" => crate::t!("editor-rich-mermaid-failed"),
        "paragraph-placeholder" => crate::t!("editor-rich-paragraph-placeholder"),
        "paragraph-placeholder-without-slash" => {
            crate::t!("editor-rich-paragraph-placeholder-without-slash")
        }
        "todo-list-placeholder" => crate::t!("editor-rich-todo-list-placeholder"),
        "list-placeholder" => crate::t!("editor-rich-list-placeholder"),
        _ => return None,
    })
}

trait RangeExt<T> {
    fn sorted(&self) -> (T, T);
}

impl<T: Ord + Clone> RangeExt<T> for Range<T> {
    fn sorted(&self) -> (T, T) {
        (
            cmp::min(&self.start, &self.end).clone(),
            cmp::max(&self.start, &self.end).clone(),
        )
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
pub mod tests;
