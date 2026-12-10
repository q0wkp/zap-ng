// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::terminal::model::test_utils::TestBlockBuilder;

/// A finished block that ran `ll` and printed `output`.
fn finished_block() -> Block {
    let mut block = TestBlockBuilder::new().build();
    block.prompt_only_precmd(PromptMetadata::default());
    block.start();
    for c in "ll".chars() {
        block.input(c);
    }
    block.preexec(Default::default());
    for c in "output".chars() {
        block.input(c);
    }
    block.finish(0);
    block
}

#[test]
fn the_preview_line_sits_between_command_and_output() {
    let mut block = finished_block();
    let height = block.height(&TranscriptScope::Terminal);
    let output_offset = block.output_grid_offset();
    assert_eq!(block.alias_preview(), None);

    block.set_alias_preview(Some("ls -alF".to_owned()));

    assert_eq!(block.alias_preview(), Some("ls -alF"));
    assert_eq!(block.alias_preview_height(), 1.0.into_lines());
    assert_eq!(
        block.height(&TranscriptScope::Terminal),
        height + 1.0.into_lines()
    );
    assert_eq!(block.output_grid_offset(), output_offset + 1.0.into_lines());
    // A click on the preview line lands between the command and the output, not in either grid.
    let preview_row = output_offset - block.padding_middle() + 0.5.into_lines();
    assert_eq!(block.find(preview_row), BlockSection::PaddingMiddle);
}

#[test]
fn a_block_without_a_command_has_no_preview_line() {
    let mut block = TestBlockBuilder::new().build();
    block.set_alias_preview(Some("ls -alF".to_owned()));
    assert_eq!(block.alias_preview_height(), Lines::zero());
    assert_eq!(block.alias_preview(), None);
}
