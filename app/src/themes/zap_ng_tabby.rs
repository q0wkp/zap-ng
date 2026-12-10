// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Tabby's terminal color schemes, offered as themes of their own.
//!
//! The schemes are Tabby's files as they are (`app/resources/tabby_color_schemes/schemes/`,
//! Xresources lines with `#define` variables; MIT, Tabby's LICENSE beside them), built into
//! the binary and parsed once. A scheme holds only terminal colors, so the rest of the
//! theme is derived from them: the background, foreground and cursor are the scheme's, the
//! details follow the background (darker on a dark one, lighter on a light one, which makes
//! a light scheme a light theme), and the accent is the cursor color where the cursor has
//! a hue of its own, otherwise the bright color that stands furthest from the background and
//! the foreground, as a theme imported from iTerm or Alacritty gets it
//! (`calculate_accent_color`).
//!
//! A scheme is chosen and stored as `ThemeKind::Tabby(<name>)`, its name being the file's.

use std::sync::LazyLock;

use pathfinder_color::ColorU;
use rust_embed::RustEmbed;
use warp_core::ui::color::pick_foreground_color;
use warp_core::ui::theme::{AnsiColors, Details, TerminalColors, WarpTheme};

use super::theme::ThemeKind;
use crate::settings::import::config::calculate_accent_color;

#[derive(RustEmbed)]
#[folder = "resources/tabby_color_schemes/schemes/"]
struct SchemeFiles;

/// The names of Tabby's own two schemes, which Tabby defines in its code rather than in a
/// file; the chooser lists them first.
pub const TABBY_DEFAULT_SCHEMES: [&str; 2] = ["Tabby Default", "Tabby Default Light"];

/// A terminal color scheme as Tabby holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabbyScheme {
    pub name: String,
    pub foreground: ColorU,
    pub background: ColorU,
    pub cursor: Option<ColorU>,
    /// The 16 ANSI colors: the 8 normal ones, then the 8 bright ones.
    pub colors: [ColorU; 16],
}

/// Reads a scheme file the way Tabby's `ColorSchemes` provider does: `#define <name> <value>`
/// lines set variables, `*.<key>: <value>` lines set the keys (a value naming a variable takes
/// the variable's value; a later line overrides an earlier one, preprocessor conditionals
/// are not followed), and `!` lines are comments. Unlike Tabby, a key line without its colon
/// (`*.color1   #b65c60`, as in Melange Dark) is read too. Returns `None` when the
/// foreground, the background or one of `color0` to `color15` is missing or not a
/// `#rrggbb` color.
pub fn parse_scheme(name: &str, text: &str) -> Option<TabbyScheme> {
    let lines = text.lines().map(str::trim);

    let mut variables = std::collections::HashMap::new();
    for line in lines.clone() {
        if let Some(rest) = line.strip_prefix("#define") {
            let mut parts = rest.split_whitespace();
            if let (Some(variable), Some(value)) = (parts.next(), parts.next()) {
                variables.insert(variable, value);
            }
        }
    }

    let mut values = std::collections::HashMap::new();
    for line in lines {
        let Some(entry) = line.strip_prefix("*.") else {
            continue;
        };
        let (key, value) = match entry.split_once(':') {
            Some((key, value)) => (key.trim(), value.trim()),
            None => match entry.split_once(char::is_whitespace) {
                Some((key, value)) => (key.trim(), value.trim()),
                None => continue,
            },
        };
        let value = variables.get(value).copied().unwrap_or(value);
        values.insert(key, value);
    }

    let color = |key: &str| values.get(key).and_then(|value| parse_hex_color(value));
    let mut colors = [ColorU::black(); 16];
    for (index, slot) in colors.iter_mut().enumerate() {
        *slot = color(&format!("color{index}"))?;
    }

    Some(TabbyScheme {
        name: name.to_owned(),
        foreground: color("foreground")?,
        background: color("background")?,
        cursor: color("cursorColor"),
        colors,
    })
}

fn parse_hex_color(value: &str) -> Option<ColorU> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(hex, 16).ok()?;
    Some(ColorU::from_u32((rgb << 8) | 0xFF))
}

/// The theme a scheme gives, derived as the module's documentation says.
pub fn theme_from_scheme(scheme: &TabbyScheme) -> WarpTheme {
    let ansi = |offset: usize| {
        let c = &scheme.colors[offset..offset + 8];
        AnsiColors::new(
            c[0].into(),
            c[1].into(),
            c[2].into(),
            c[3].into(),
            c[4].into(),
            c[5].into(),
            c[6].into(),
            c[7].into(),
        )
    };
    let normal = ansi(0);
    let bright = ansi(8);
    let cursor = scheme.cursor.unwrap_or(scheme.foreground);
    let accent = accent_color(scheme.background, scheme.foreground, cursor, bright);
    let details = if is_dark(scheme.background) {
        Details::Darker
    } else {
        Details::Lighter
    };

    WarpTheme::new(
        scheme.background.into(),
        scheme.foreground,
        accent.into(),
        Some(cursor.into()),
        Some(details),
        TerminalColors::new(normal, bright),
        None,
        Some(scheme.name.clone()),
        None,
    )
}

/// Whether text on `background` is best white, as the theme creator decides it.
pub fn is_dark(background: ColorU) -> bool {
    pick_foreground_color(background) == ColorU::white()
}

/// The cursor color where it has a hue of its own; a grey or white cursor (most schemes)
/// would make a colorless accent, so the accent is then picked from the bright colors.
fn accent_color(
    background: ColorU,
    foreground: ColorU,
    cursor: ColorU,
    bright: AnsiColors,
) -> ColorU {
    if has_hue(cursor) && cursor != background {
        cursor
    } else {
        // Passing the foreground as the cursor makes it pick from the bright colors.
        calculate_accent_color(background, foreground, foreground, bright)
    }
}

/// A color counts as having a hue when its channels spread over at least a quarter of the
/// range.
fn has_hue(color: ColorU) -> bool {
    let max = color.r.max(color.g).max(color.b);
    let min = color.r.min(color.g).min(color.b);
    max - min >= 64
}

/// Every scheme built into the binary, parsed once, in the chooser's order: Tabby's own two
/// first, then the rest by name, case ignored.
pub fn schemes() -> &'static [TabbyScheme] {
    static SCHEMES: LazyLock<Vec<TabbyScheme>> = LazyLock::new(|| {
        let mut schemes: Vec<TabbyScheme> = SchemeFiles::iter()
            .filter_map(|name| {
                let file = SchemeFiles::get(&name)?;
                let text = String::from_utf8_lossy(&file.data);
                let scheme = parse_scheme(&name, &text);
                if scheme.is_none() {
                    log::warn!("Tabby color scheme {name} could not be read");
                }
                scheme
            })
            .collect();
        schemes.sort_by_key(|scheme| sort_key(&scheme.name));
        schemes
    });
    &SCHEMES
}

/// Orders scheme names as the chooser lists them.
pub fn sort_key(name: &str) -> (usize, String) {
    let rank = TABBY_DEFAULT_SCHEMES
        .iter()
        .position(|default| *default == name)
        .unwrap_or(TABBY_DEFAULT_SCHEMES.len());
    (rank, name.to_lowercase())
}

/// The themes of all schemes, for the theme registry.
pub fn themes() -> impl Iterator<Item = (ThemeKind, WarpTheme)> {
    static THEMES: LazyLock<Vec<(ThemeKind, WarpTheme)>> = LazyLock::new(|| {
        schemes()
            .iter()
            .map(|scheme| {
                (
                    ThemeKind::Tabby(scheme.name.clone()),
                    theme_from_scheme(scheme),
                )
            })
            .collect()
    });
    THEMES.iter().cloned()
}

#[cfg(test)]
#[path = "zap_ng_tabby_tests.rs"]
mod tests;
