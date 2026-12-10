// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::any::Any;

use anyhow::Result;
use futures::FutureExt as _;
use pathfinder_geometry::vector::{Vector2F, Vector2I};
use warpui::fonts::{Cache as FontCache, FamilyId, FontId, GlyphId, Metrics, Properties};
use warpui::platform::{self, LoadedSystemFonts, TextLayoutSystem};
use warpui::text_layout::{ClipConfig, Line, TextAlignment, TextFrame};

use super::fallback_glyph_for_char;
use crate::terminal::grid_renderer::CellGlyphCache;

/// Family and font ids of the mock fonts: one with ASCII only, two with a few Han characters,
/// and the system fallback.
const LATIN: usize = 1;
const CJK_ONE: usize = 2;
const CJK_TWO: usize = 3;
/// The system's own fallback, which has every character.
const SYSTEM: usize = 4;

/// A font database whose family `n` is font `n`, each covering the characters
/// [`CoverageFontDb::glyph_for_char`] gives it, with [`SYSTEM`] as the system's fallback.
struct CoverageFontDb;

struct NoLoadedFonts;

impl LoadedSystemFonts for NoLoadedFonts {
    fn as_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}

impl platform::FontDB for CoverageFontDb {
    fn load_from_bytes(&mut self, _name: &str, _bytes: Vec<Vec<u8>>) -> Result<FamilyId> {
        Ok(FamilyId(0))
    }

    #[cfg(not(target_family = "wasm"))]
    fn load_from_system(&mut self, _font_family: &str) -> Result<FamilyId> {
        Ok(FamilyId(0))
    }

    #[cfg(not(target_family = "wasm"))]
    fn load_all_system_fonts(
        &self,
    ) -> futures::future::BoxFuture<'static, Box<dyn LoadedSystemFonts>> {
        futures::future::ready(Box::new(NoLoadedFonts) as Box<dyn LoadedSystemFonts>).boxed()
    }

    #[cfg(not(target_family = "wasm"))]
    fn process_loaded_system_fonts(
        &mut self,
        _loaded_system_fonts: Box<dyn LoadedSystemFonts>,
    ) -> Vec<(Option<FamilyId>, warpui::fonts::FontInfo)> {
        Vec::new()
    }

    fn family_id_for_name(&self, _name: &str) -> Option<FamilyId> {
        None
    }

    fn alias_family(&mut self, family: FamilyId) -> Result<FamilyId> {
        Ok(family)
    }

    fn load_family_name_from_id(&self, _id: FamilyId) -> Option<String> {
        None
    }

    fn select_font(&self, family_id: FamilyId, _properties: Properties) -> FontId {
        FontId(family_id.0)
    }

    fn fallback_fonts(&self, _character: char, _font_id: FontId) -> Vec<FontId> {
        vec![FontId(SYSTEM)]
    }

    fn font_metrics(&self, _font_id: FontId) -> Metrics {
        Metrics {
            units_per_em: 2048,
            ascent: 1901,
            descent: -483,
            line_gap: 0,
        }
    }

    fn glyph_advance(&self, _font_id: FontId, _glyph_id: GlyphId) -> Result<Vector2I> {
        Ok(Vector2I::zero())
    }

    fn glyph_raster_bounds(
        &self,
        _font_id: FontId,
        _size: f32,
        _glyph_id: GlyphId,
        _scale: Vector2F,
        _glyph_config: &warpui::rendering::GlyphConfig,
    ) -> Result<pathfinder_geometry::rect::RectI> {
        Ok(pathfinder_geometry::rect::RectI::default())
    }

    fn glyph_typographic_bounds(
        &self,
        _font_id: FontId,
        _glyph_id: GlyphId,
    ) -> Result<pathfinder_geometry::rect::RectI> {
        Ok(pathfinder_geometry::rect::RectI::default())
    }

    fn rasterize_glyph(
        &self,
        _font_id: FontId,
        _size: f32,
        _glyph_id: GlyphId,
        _scale: Vector2F,
        _subpixel_alignment: warpui::fonts::SubpixelAlignment,
        _glyph_config: &warpui::rendering::GlyphConfig,
        _format: warpui::fonts::canvas::RasterFormat,
    ) -> Result<warpui::fonts::RasterizedGlyph> {
        Ok(warpui::fonts::RasterizedGlyph {
            canvas: warpui::fonts::canvas::Canvas {
                pixels: Vec::new(),
                size: pathfinder_geometry::vector::vec2i(0, 0),
                row_stride: 0,
                format: warpui::fonts::canvas::RasterFormat::Rgba32,
            },
            is_emoji: false,
        })
    }

    fn glyph_for_char(&self, font_id: FontId, char: char) -> Option<GlyphId> {
        let covered = match font_id.0 {
            LATIN => char.is_ascii(),
            CJK_ONE => char == '中',
            CJK_TWO => char == '中' || char == '日',
            SYSTEM => true,
            _ => false,
        };
        covered.then_some(char as GlyphId)
    }

    fn text_layout_system(&self) -> &dyn TextLayoutSystem {
        self
    }
}

impl TextLayoutSystem for CoverageFontDb {
    fn layout_line(
        &self,
        _text: &str,
        line_style: platform::LineStyle,
        _style_runs: &[(std::ops::Range<usize>, warpui::text_layout::StyleAndFont)],
        _max_width: f32,
        _clip_config: ClipConfig,
    ) -> Line {
        Line::empty(line_style.font_size, line_style.line_height_ratio, 0)
    }

    fn layout_text(
        &self,
        _text: &str,
        line_style: platform::LineStyle,
        _style_runs: &[(std::ops::Range<usize>, warpui::text_layout::StyleAndFont)],
        _max_width: f32,
        _max_height: f32,
        _alignment: TextAlignment,
        _first_line_head_indent: Option<f32>,
    ) -> TextFrame {
        TextFrame::empty(line_style.font_size, line_style.line_height_ratio)
    }
}

fn font_cache() -> FontCache {
    FontCache::new(Box::new(CoverageFontDb))
}

#[test]
fn the_first_font_in_the_list_that_has_the_character_draws_it() {
    let font_cache = font_cache();
    let families = [FamilyId(CJK_ONE), FamilyId(CJK_TWO)];

    let (family, (_, font)) =
        fallback_glyph_for_char(&font_cache, &families, Properties::default(), '中').unwrap();
    assert_eq!((family, font), (FamilyId(CJK_ONE), FontId(CJK_ONE)));

    let (family, (_, font)) =
        fallback_glyph_for_char(&font_cache, &families, Properties::default(), '日').unwrap();
    assert_eq!((family, font), (FamilyId(CJK_TWO), FontId(CJK_TWO)));
}

#[test]
fn the_order_of_the_list_decides() {
    let font_cache = font_cache();
    let families = [FamilyId(CJK_TWO), FamilyId(CJK_ONE)];

    let (family, _) =
        fallback_glyph_for_char(&font_cache, &families, Properties::default(), '中').unwrap();
    assert_eq!(family, FamilyId(CJK_TWO));
}

#[test]
fn no_font_in_the_list_has_the_character() {
    let font_cache = font_cache();
    let families = [FamilyId(CJK_ONE), FamilyId(CJK_TWO)];

    assert_eq!(
        fallback_glyph_for_char(&font_cache, &families, Properties::default(), '한'),
        None
    );
    assert_eq!(
        fallback_glyph_for_char(&font_cache, &[], Properties::default(), '中'),
        None
    );
}

#[test]
fn a_cell_keeps_the_terminal_font_for_what_it_has_and_falls_back_in_order() {
    let font_cache = font_cache();
    let families = [FamilyId(CJK_ONE), FamilyId(CJK_TWO)];
    let mut glyphs = CellGlyphCache::default();
    let mut font_of = |ch| {
        glyphs
            .glyph_for_char(
                ch,
                FontId(LATIN),
                &families,
                Properties::default(),
                &font_cache,
            )
            .map(|(_, font)| font)
    };

    assert_eq!(font_of('a'), Some(FontId(LATIN)));
    assert_eq!(font_of('中'), Some(FontId(CJK_ONE)));
    assert_eq!(font_of('日'), Some(FontId(CJK_TWO)));
}

#[test]
fn a_character_drawn_before_through_the_system_fallback_still_takes_the_list() {
    let font_cache = font_cache();
    // An earlier draw, before any fallback font was set, filled the cache's entry for the
    // terminal font and '中' with the system's glyph.
    let (_, font) = font_cache
        .glyph_for_char(FontId(LATIN), '中', true)
        .unwrap();
    assert_eq!(font, FontId(SYSTEM));

    let families = [FamilyId(CJK_TWO)];
    let mut glyphs = CellGlyphCache::default();
    let glyph = glyphs.glyph_for_char(
        '中',
        FontId(LATIN),
        &families,
        Properties::default(),
        &font_cache,
    );
    assert_eq!(glyph.map(|(_, font)| font), Some(FontId(CJK_TWO)));

    // Without fallback fonts the system's glyph is drawn, as before.
    let mut glyphs = CellGlyphCache::default();
    let glyph = glyphs.glyph_for_char('中', FontId(LATIN), &[], Properties::default(), &font_cache);
    assert_eq!(glyph.map(|(_, font)| font), Some(FontId(SYSTEM)));
}
