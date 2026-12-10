// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The terminal's fallback fonts in the grid renderer: a character the terminal font lacks is
//! drawn with the first fallback font, in the order the settings list them, that has it. Only
//! when none has it does the framework's own fallback (the bundled and the system fonts) draw it.

use warpui::fonts::{Cache as FontCache, FamilyId, FontId, GlyphId, Properties};

/// The glyph for `ch` in `font` itself, if it has one.
///
/// The font cache keeps one entry per font and character, and once a lookup with
/// `include_fallback_fonts` has filled it, a lookup without returns that entry too: a glyph of
/// another font (the bundled or the system fallback). Such a glyph does not count as the font's
/// own, or the fallback fonts set later would never be asked for characters drawn before.
pub(super) fn own_glyph_for_char(
    font_cache: &FontCache,
    font: FontId,
    ch: char,
) -> Option<(GlyphId, FontId)> {
    font_cache
        .glyph_for_char(font, ch, false)
        .filter(|(_, glyph_font)| *glyph_font == font)
}

/// The first of `fallback_families` that has a glyph for `ch`, with that glyph and the font it
/// is in. The fonts are looked at with `properties` (bold, italic) as the cell asks for.
pub(super) fn fallback_glyph_for_char(
    font_cache: &FontCache,
    fallback_families: &[FamilyId],
    properties: Properties,
    ch: char,
) -> Option<(FamilyId, (GlyphId, FontId))> {
    fallback_families.iter().find_map(|&family| {
        let font = font_cache.select_font(family, properties);
        own_glyph_for_char(font_cache, font, ch).map(|glyph| (family, glyph))
    })
}

#[cfg(test)]
#[path = "zap_ng_fallback_fonts_tests.rs"]
mod tests;
