// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: MIT AND AGPL-3.0-only

//! The family aliases of the platform font databases ([`crate::platform::FontDB::alias_family`]).

use anyhow::Result;

use crate::elements::DEFAULT_UI_LINE_HEIGHT_RATIO;
use crate::fonts::{FamilyId, Properties, Style, Weight, init_fonts};
use crate::platform::{FontDB as _, LineStyle};
use crate::text_layout::{ClipConfig, DEFAULT_TOP_BOTTOM_RATIO, StyleAndFont, TextStyle};

#[test]
fn an_alias_is_a_family_of_its_own_with_the_same_fonts() -> Result<()> {
    let (mut font_db, roboto) = init_fonts();
    let alias = font_db.alias_family(roboto)?;
    assert_ne!(alias, roboto);

    let name = font_db
        .load_family_name_from_id(roboto)
        .expect("Roboto has a name");
    assert_eq!(font_db.load_family_name_from_id(alias), Some(name.clone()));
    assert_eq!(font_db.family_id_for_name(&name), Some(roboto));

    for properties in [
        Properties::default(),
        Properties::default().weight(Weight::Bold),
        Properties::default().style(Style::Italic),
    ] {
        assert_eq!(
            font_db.select_font(alias, properties),
            font_db.select_font(roboto, properties)
        );
    }

    let another = font_db.alias_family(roboto)?;
    assert_ne!(another, alias);
    assert_eq!(font_db.family_id_for_name(&name), Some(roboto));
    Ok(())
}

#[test]
fn text_in_an_alias_is_laid_out_in_the_family_s_fonts() -> Result<()> {
    let (mut font_db, roboto) = init_fonts();
    let alias = font_db.alias_family(roboto)?;
    let text = "Fallback fonts";
    let line_style = LineStyle {
        font_size: 16.,
        line_height_ratio: DEFAULT_UI_LINE_HEIGHT_RATIO,
        baseline_ratio: DEFAULT_TOP_BOTTOM_RATIO,
        fixed_width_tab_size: None,
    };
    let layout = |family: FamilyId| {
        font_db.text_layout_system().layout_line(
            text,
            line_style,
            &[(
                0..text.chars().count(),
                StyleAndFont::new(family, Properties::default(), TextStyle::new()),
            )],
            f32::MAX,
            ClipConfig::default(),
        )
    };
    let in_family = layout(roboto);
    let in_alias = layout(alias);

    assert_eq!(in_alias.width, in_family.width);
    assert_eq!(
        in_alias
            .runs
            .iter()
            .map(|run| run.font_id)
            .collect::<Vec<_>>(),
        in_family
            .runs
            .iter()
            .map(|run| run.font_id)
            .collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn an_unknown_family_has_no_alias() {
    let (mut font_db, _roboto) = init_fonts();
    assert!(font_db.alias_family(FamilyId(usize::MAX)).is_err());
}
