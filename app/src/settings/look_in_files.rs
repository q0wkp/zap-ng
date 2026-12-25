// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The theme and the interface font the settings files ask for, read from their text: for the
//! window that opens before the settings do, while a plugin may be converting these very files.
//!
//! Nothing is written, and whatever can't be read as it is now gives way to something else.

use std::io::ErrorKind;
use std::path::Path;

use settings::Setting;
use settings_value::SettingsValue as _;
use warp_core::ui::appearance::DEFAULT_UI_FONT_SIZE;
use warp_core::ui::theme::WarpTheme;
use warpui::platform::SystemTheme;

use super::{
    SystemThemes, Theme, UI_FONT_SIZE_MAX, UI_FONT_SIZE_MIN, UiFallbackFontNames, UiFontName,
    UiFontSize, UseSystemTheme,
};
use crate::themes::default_themes::{dark_theme, light_theme};
use crate::themes::theme::{ThemeKind, WarpThemeConfig};

/// What a window that opens before the settings do looks like.
pub struct LookInFiles {
    pub theme: WarpTheme,
    /// `None` for the font ZapNG comes with.
    pub ui_font_name: Option<String>,
    pub ui_font_size: f32,
    pub ui_fallback_font_names: Vec<String>,
}

impl LookInFiles {
    /// Reads the files as they are at this moment.
    pub fn read(system_theme: SystemTheme) -> Self {
        Self::of(
            text_of(&super::user_preferences_toml_file_path()).as_deref(),
            text_of(&super::zap_ng_file::zap_ng_settings_file_path()).as_deref(),
            system_theme,
        )
    }

    /// The look `settings.toml` and `zap-ng.toml` with these texts give; `None` for a file that
    /// can't be read.
    fn of(settings: Option<&str>, zap_ng: Option<&str>, system_theme: SystemTheme) -> Self {
        let parse = |text: Option<&str>| text?.parse::<toml::Table>().ok();
        let (settings, zap_ng) = (parse(settings), parse(zap_ng));
        let theme = settings
            .as_ref()
            .and_then(|settings| theme_in(settings, system_theme))
            .unwrap_or_else(|| match system_theme {
                SystemTheme::Dark => dark_theme(),
                SystemTheme::Light => light_theme(),
            });
        // `settings.toml` is where the font was before ZapNG had a file of its own, which may not
        // be converted yet.
        let files = || [&zap_ng, &settings].into_iter().flatten();
        Self {
            theme,
            ui_font_name: files()
                .find_map(value_in::<UiFontName>)
                .filter(|name| !name.is_empty()),
            ui_font_size: files()
                .find_map(value_in::<UiFontSize>)
                .filter(|size| size.is_finite())
                .unwrap_or(DEFAULT_UI_FONT_SIZE)
                .clamp(UI_FONT_SIZE_MIN, UI_FONT_SIZE_MAX),
            ui_fallback_font_names: files()
                .find_map(value_in::<UiFallbackFontNames>)
                .unwrap_or_default(),
        }
    }
}

/// The text of a settings file; `None` for one that can't be read. A file that is not there yet
/// sets nothing, which the main window starts with too.
fn text_of(path: &Path) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == ErrorKind::NotFound => Some(String::new()),
        Err(_) => None,
    }
}

/// The theme in use, or else the other one these settings name for now, if either can be loaded.
fn theme_in(settings: &toml::Table, system_theme: SystemTheme) -> Option<WarpTheme> {
    let fixed = value_or_default::<Theme>(settings);
    let of_system = value_or_default::<SystemThemes>(settings).map(|themes| match system_theme {
        SystemTheme::Dark => themes.dark,
        SystemTheme::Light => themes.light,
    });
    let kinds = if value_in::<UseSystemTheme>(settings).unwrap_or_default() {
        // The default for a fixed theme is dark, which the system may not be.
        [of_system, value_in::<Theme>(settings)]
    } else {
        [fixed, of_system]
    };
    kinds.iter().flatten().find_map(load_theme)
}

fn load_theme(kind: &ThemeKind) -> Option<WarpTheme> {
    match kind {
        ThemeKind::Custom(theme) | ThemeKind::CustomBase16(theme) => {
            let path = theme.path();
            path.is_file()
                .then(|| crate::user_config::util::from_yaml(path).ok())
                .flatten()
        }
        _ => WarpThemeConfig::new()
            .theme_items()
            .find_map(|(name, theme)| (name == kind).then(|| theme.clone())),
    }
}

/// What a settings file says of the setting `S`, if anything that can be read.
fn value_in<S: Setting>(settings: &toml::Table) -> Option<S::Value> {
    S::Value::from_file_value(&serde_json::to_value(entry::<S>(settings)?).ok()?)
}

/// Like [`value_in`], with the setting's default where the file does not mention it; `None` is
/// left for what it says and can't be read.
fn value_or_default<S: Setting>(settings: &toml::Table) -> Option<S::Value> {
    match entry::<S>(settings) {
        Some(_) => value_in::<S>(settings),
        None => Some(S::default_value()),
    }
}

/// Every setting read here has the same path in both files.
fn entry<S: Setting>(settings: &toml::Table) -> Option<&toml::Value> {
    let mut keys = S::toml_path()?.split('.');
    let first = settings.get(keys.next()?)?;
    keys.try_fold(first, |value, key| value.get(key))
}

#[cfg(test)]
#[path = "look_in_files_tests.rs"]
mod tests;
