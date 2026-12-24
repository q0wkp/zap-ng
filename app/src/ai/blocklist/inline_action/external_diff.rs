// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Read-only views of the changes a third-party agent makes, or asks to make, to a file.

use std::path::Path;

use ai::diff_validation::{DiffDelta, DiffType};
use similar::{ChangeTag, DiffOp, TextDiff};
use warp_editor::content::buffer::InitialBufferState;
use warp_editor::render::element::VerticalExpansionBehavior;
use warp_util::standardized_path::StandardizedPath;
use warpui::{View, ViewContext, ViewHandle};

use crate::code::editor::view::{CodeEditorRenderOptions, CodeEditorView};
use crate::code::inline_diff::InlineDiffView;
use crate::editor::InteractionState;

/// How many unchanged lines are shown around a change.
const CONTEXT_LINES: usize = 3;

/// Read-only views of the change of `old_text`, `None` for a new file, into `new_text`, one to
/// each place it touches.
pub(super) fn diff_views<V: View>(
    path: &str,
    old_text: Option<&str>,
    new_text: &str,
    ctx: &mut ViewContext<V>,
) -> Vec<ViewHandle<InlineDiffView>> {
    // The newline that ends both texts would be drawn as an empty last line.
    let (old_text, new_text) = match (old_text, new_text.strip_suffix('\n')) {
        (None, Some(new_text)) => (None, new_text),
        (Some(old_text), Some(trimmed)) => match old_text.strip_suffix('\n') {
            Some(old_text) => (Some(old_text), trimmed),
            None => (Some(old_text), new_text),
        },
        (old_text, None) => (old_text, new_text),
    };
    let pieces = match old_text {
        None => vec![(String::new(), DiffType::creation(new_text.to_owned()))],
        Some(old_text) => hunks(old_text, new_text)
            .into_iter()
            .map(|(old, new)| {
                let deltas = line_deltas(&old, &new);
                (old, DiffType::update(deltas, None))
            })
            .collect(),
    };
    pieces
        .into_iter()
        .map(|(old_text, diff_type)| {
            let editor = ctx.add_typed_action_view(|ctx| {
                CodeEditorView::new(
                    None,
                    None,
                    CodeEditorRenderOptions::new(VerticalExpansionBehavior::InfiniteHeight),
                    ctx,
                )
                // The agent may have sent a part of the file, so its line numbers are unknown.
                .with_show_line_numbers(false)
            });
            editor.update(ctx, |editor, ctx| {
                editor.set_language_with_local_path(Path::new(path), ctx);
                editor.reset(InitialBufferState::plain_text(&old_text), ctx);
                editor.set_show_nav_bar(false);
                editor.set_interaction_state(InteractionState::Selectable, ctx);
            });
            // Without a registered file, the view neither edits nor saves anything.
            let path = StandardizedPath::try_new(path).ok();
            ctx.add_typed_action_view(|ctx| {
                InlineDiffView::new(editor, Some(diff_type), None, path, ctx)
            })
        })
        .collect()
}

/// How many lines the change of `old_text` into `new_text` adds and removes.
pub(super) fn line_counts(old_text: &str, new_text: &str) -> (usize, usize) {
    TextDiff::from_lines(old_text, new_text)
        .iter_all_changes()
        .fold((0, 0), |(added, removed), change| match change.tag() {
            ChangeTag::Insert => (added + 1, removed),
            ChangeTag::Delete => (added, removed + 1),
            ChangeTag::Equal => (added, removed),
        })
}

/// The changed places of a text, each with a few unchanged lines around it.
fn hunks(old_text: &str, new_text: &str) -> Vec<(String, String)> {
    let diff = TextDiff::from_lines(old_text, new_text);
    diff.grouped_ops(CONTEXT_LINES)
        .iter()
        .filter_map(|group| {
            let (first, last) = (group.first()?, group.last()?);
            let old = first.old_range().start..last.old_range().end;
            let new = first.new_range().start..last.new_range().end;
            Some((
                diff.old_slices()[old].concat(),
                diff.new_slices()[new].concat(),
            ))
        })
        .collect()
}

/// The lines to replace, counted from 1, to turn `old_text` into `new_text`.
fn line_deltas(old_text: &str, new_text: &str) -> Vec<DiffDelta> {
    let diff = TextDiff::from_lines(old_text, new_text);
    diff.ops()
        .iter()
        .filter(|op| !matches!(op, DiffOp::Equal { .. }))
        .map(|op| {
            let old = op.old_range();
            DiffDelta {
                replacement_line_range: old.start + 1..old.end + 1,
                insertion: diff.new_slices()[op.new_range()].concat(),
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "external_diff_tests.rs"]
mod tests;
