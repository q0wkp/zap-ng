// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: MIT AND AGPL-3.0-only

use std::collections::HashMap;
use std::ops::Range;

use super::{FamilyFallbacks, FamilyId, Properties};
use crate::platform::{self, LineStyle};
use crate::text_layout::{ClipConfig, Line, StyleAndFont, TextAlignment, TextFrame, TextStyle};

const LATIN: FamilyId = FamilyId(1);
const CJK_ONE: FamilyId = FamilyId(2);
const CJK_TWO: FamilyId = FamilyId(3);
const OTHER: FamilyId = FamilyId(4);

/// A platform whose families cover: LATIN and OTHER ASCII, CJK_ONE '中', CJK_TWO '中' and '日'.
struct Coverage;

impl platform::TextLayoutSystem for Coverage {
    fn layout_line(
        &self,
        _text: &str,
        line_style: LineStyle,
        _style_runs: &[(Range<usize>, StyleAndFont)],
        _max_width: f32,
        _clip_config: ClipConfig,
    ) -> Line {
        Line::empty(line_style.font_size, line_style.line_height_ratio, 0)
    }

    fn layout_text(
        &self,
        _text: &str,
        line_style: LineStyle,
        _style_runs: &[(Range<usize>, StyleAndFont)],
        _max_width: f32,
        _max_height: f32,
        _alignment: TextAlignment,
        _first_line_head_indent: Option<f32>,
    ) -> TextFrame {
        TextFrame::empty(line_style.font_size, line_style.line_height_ratio)
    }

    fn has_glyph(&self, family: FamilyId, _properties: Properties, ch: char) -> bool {
        match family {
            LATIN | OTHER => ch.is_ascii(),
            CJK_ONE => ch == '中',
            CJK_TWO => ch == '中' || ch == '日',
            _ => false,
        }
    }
}

fn fallbacks(lists: &[(FamilyId, &[FamilyId])]) -> FamilyFallbacks {
    FamilyFallbacks {
        lists: lists
            .iter()
            .map(|(family, list)| (*family, list.to_vec()))
            .collect::<HashMap<_, _>>(),
        resolved: Default::default(),
    }
}

fn run(range: Range<usize>, family: FamilyId) -> (Range<usize>, StyleAndFont) {
    (
        range,
        StyleAndFont::new(family, Properties::default(), TextStyle::new()),
    )
}

#[test]
fn characters_the_font_lacks_go_to_the_first_listed_family_that_has_them() {
    let fallbacks = fallbacks(&[(LATIN, &[CJK_ONE, CJK_TWO])]);
    let split = fallbacks.split_runs("ab中日c", &[run(0..5, LATIN)], &Coverage);
    assert_eq!(
        split,
        Some(vec![
            run(0..2, LATIN),
            run(2..3, CJK_ONE),
            run(3..4, CJK_TWO),
            run(4..5, LATIN),
        ])
    );
}

#[test]
fn the_order_of_the_list_decides_and_an_uncovered_character_stays() {
    let fallbacks = fallbacks(&[(LATIN, &[CJK_TWO, CJK_ONE])]);
    let split = fallbacks.split_runs("中한", &[run(0..2, LATIN)], &Coverage);
    assert_eq!(split, Some(vec![run(0..1, CJK_TWO), run(1..2, LATIN)]));
}

#[test]
fn runs_of_families_without_a_list_are_kept() {
    let fallbacks = fallbacks(&[(LATIN, &[CJK_ONE])]);
    assert_eq!(
        fallbacks.split_runs("中", &[run(0..1, OTHER)], &Coverage),
        None
    );

    let split = fallbacks.split_runs("中中", &[run(0..1, OTHER), run(1..2, LATIN)], &Coverage);
    assert_eq!(split, Some(vec![run(0..1, OTHER), run(1..2, CJK_ONE)]));

    let split = fallbacks.split_runs("", &[run(0..0, LATIN)], &Coverage);
    assert_eq!(split, Some(vec![run(0..0, LATIN)]));
}
