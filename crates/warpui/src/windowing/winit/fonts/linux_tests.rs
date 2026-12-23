use std::ffi::CString;

use fontconfig::{FC_FAMILY, Pattern, sort_fonts};

use super::super::ValidateFontSupportsEn;
use super::super::font_handle::FontData;
use super::FontconfigLoader;
use crate::fonts::Properties;

/// A family Fontconfig has no font of, as for the fonts that are bundled and loaded from memory.
const UNKNOWN_FAMILY: &str = "Family Fontconfig Does Not Know";

#[test]
fn fallback_fonts_keep_the_font_substituted_for_an_unknown_family() {
    let loader = FontconfigLoader::new().expect("Fontconfig initializes");

    let mut pattern = Pattern::new(&loader.fc);
    pattern.add_string(FC_FAMILY, &CString::new(UNKNOWN_FAMILY).unwrap());
    let sorted = sort_fonts(&pattern, true /* trim */);
    let Some(first) = sorted.iter().next() else {
        // No fonts installed: nothing to fall back to.
        return;
    };
    let substitute = first.filename().map(ToOwned::to_owned);
    if FontconfigLoader::parse_font(first, ValidateFontSupportsEn::No).is_err() {
        // A font the loader cannot use (a bitmap font) is left out whatever the order.
        return;
    }
    let substitute = substitute.expect("a parsed font has a file");

    let fallbacks = loader
        .fallback_fonts(UNKNOWN_FAMILY, Properties::default())
        .expect("fallback fonts");
    let paths: Vec<_> = fallbacks
        .into_iter()
        .filter_map(|font| match font.into_data() {
            FontData::Path { path, .. } => Some(path),
            FontData::Bytes(_) => None,
        })
        .collect();
    assert!(
        paths
            .iter()
            .any(|path| path.to_str() == Some(substitute.as_str())),
        "the font Fontconfig substitutes for an unknown family ({substitute}) is a fallback, got {paths:?}"
    );
}
