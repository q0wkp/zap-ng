// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;
use crate::settings::zap_ng_file::ZAP_NG_SETTINGS;

/// The theme `settings.toml` gives with these lines in its `[appearance.themes]`, while the system
/// is dark and while it is light.
fn themes(lines: &str) -> [WarpTheme; 2] {
    let settings = format!("[appearance.themes]\n{lines}\n");
    [SystemTheme::Dark, SystemTheme::Light]
        .map(|system_theme| LookInFiles::of(Some(&settings), None, system_theme).theme)
}

fn built_in(kind: ThemeKind) -> WarpTheme {
    WarpThemeConfig::new().theme(&kind)
}

fn dracula() -> WarpTheme {
    built_in(ThemeKind::Dracula)
}

fn solarized_light() -> WarpTheme {
    built_in(ThemeKind::SolarizedLight)
}

fn of_the_system() -> [WarpTheme; 2] {
    [dark_theme(), light_theme()]
}

const PAIR: &str = r#"selected_system_themes = { light = "solarized_light", dark = "dracula" }"#;

#[test]
fn the_theme_is_the_one_in_use() {
    assert_eq!(themes(r#"theme = "dracula""#), [dracula(), dracula()]);
    // A theme for the system's look is not in use until the theme follows the system.
    assert_eq!(
        themes(&format!("theme = \"light\"\n{PAIR}")),
        [light_theme(), light_theme()]
    );
    assert_eq!(
        themes(&format!("theme = \"light\"\nsystem_theme = true\n{PAIR}")),
        [dracula(), solarized_light()]
    );
    assert_eq!(
        themes("theme = \"dracula\"\nsystem_theme = true"),
        of_the_system()
    );
    // The user chose none, so ZapNG has its own.
    let own = built_in(ThemeKind::Adeberry);
    assert_eq!(themes(""), [own.clone(), own]);
}

#[test]
fn a_file_that_is_not_there_yet_sets_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.toml");
    assert_eq!(text_of(&path).as_deref(), Some(""));
    std::fs::write(&path, b"theme = \"\xff\"").unwrap();
    assert_eq!(text_of(&path), None);
}

#[test]
fn a_custom_theme_is_read_from_its_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("sunset.yaml");
    let line = format!(
        "theme = {{ custom = {{ name = \"Sunset\", path = \"{}\" }} }}",
        path.display()
    );
    // Without its file another theme the settings name is taken, or else the system's.
    assert_eq!(themes(&line), of_the_system());
    assert_eq!(
        themes(&format!("{line}\n{PAIR}")),
        [dracula(), solarized_light()]
    );
    std::fs::write(&path, "half a").unwrap();
    assert_eq!(themes(&line), of_the_system());

    let mut theme = dracula();
    theme.set_name("Sunset".to_owned());
    std::fs::write(&path, serde_yaml::to_string(&theme).unwrap()).unwrap();
    assert_eq!(themes(&line), [theme.clone(), theme]);
}

#[test]
fn what_cannot_be_read_gives_way_to_another_theme() {
    assert_eq!(themes("theme = \"no such theme\""), of_the_system());
    assert_eq!(
        themes("theme = \"dracula\"\nsystem_theme = true\nselected_system_themes = 3"),
        [dracula(), dracula()]
    );
    for settings in [None, Some("not [toml")] {
        assert_eq!(
            [SystemTheme::Dark, SystemTheme::Light].map(|system_theme| LookInFiles::of(
                settings,
                None,
                system_theme
            )
            .theme),
            of_the_system()
        );
    }
}

#[test]
fn the_interface_font_is_in_either_file() {
    let font = |settings: Option<&str>, zap_ng: Option<&str>| {
        let look = LookInFiles::of(settings, zap_ng, SystemTheme::Dark);
        (
            look.ui_font_name,
            look.ui_font_size,
            look.ui_fallback_font_names,
        )
    };
    let named = |name: &str, size| {
        format!(
            "[appearance.text]\nui_font_name = \"{name}\"\nui_font_size = {size}\n\
             ui_fallback_font_names = [\"Of {name}\"]\n"
        )
    };
    let expected = |name: &str, size| (Some(name.to_owned()), size, vec![format!("Of {name}")]);
    let (old, new) = (named("Inter", "15.5"), named("Noto Sans", "14"));

    assert_eq!(font(Some(&old), None), expected("Inter", 15.5));
    assert_eq!(font(Some(&old), Some(&new)), expected("Noto Sans", 14.));
    assert_eq!(font(None, None), (None, DEFAULT_UI_FONT_SIZE, vec![]));
    assert_eq!(
        font(None, Some(&named("", "900"))),
        (None, UI_FONT_SIZE_MAX, vec!["Of ".to_owned()])
    );
    assert_eq!(
        font(None, Some("[appearance.text]\nui_font_name = 3")),
        (None, DEFAULT_UI_FONT_SIZE, vec![])
    );
}

#[test]
fn the_settings_are_under_the_same_path_in_both_files() {
    for path in [
        UiFontName::toml_path(),
        UiFontSize::toml_path(),
        UiFallbackFontNames::toml_path(),
    ] {
        let path = path.unwrap();
        assert!(ZAP_NG_SETTINGS.contains(&(path, path)));
    }
    for path in [
        Theme::toml_path(),
        UseSystemTheme::toml_path(),
        SystemThemes::toml_path(),
    ] {
        let path = path.unwrap();
        assert!(ZAP_NG_SETTINGS.iter().all(|(setting, _)| *setting != path));
    }
}
