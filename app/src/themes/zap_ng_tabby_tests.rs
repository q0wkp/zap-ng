// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use settings_value::SettingsValue as _;
use warp_core::ui::theme::ColorScheme;
use warp_core::ui::theme::color::CustomDetails;

use super::*;
use crate::themes::theme::WarpThemeConfig;

/// Base16 Default Dark as Tabby ships it: variables, a conditional whose two branches both
/// set the background, and more than 16 colors.
const WITH_DEFINES: &str = "\
! Base16 Default Dark
#define base00 #181818
#define base05 #d8d8d8
#define base07 #f8f8f8
#define base08 #ab4642
#define base0A #f7ca88
#define base0B #a1b56c
#define base0C #86c1b9
#define base0D #7cafc2
#define base0E #ba8baf
#define base03 #585858

*.foreground:   base05
#ifdef background_opacity
*.background:   [background_opacity]base00
#else
*.background:   base00
#endif
*.cursorColor:  base05

*.color0:       base00
*.color1:       base08
*.color2:       base0B
*.color3:       base0A
*.color4:       base0D
*.color5:       base0E
*.color6:       base0C
*.color7:       base05
*.color8:       base03
*.color9:       base08
*.color10:      base0B
*.color11:      base0A
*.color12:      base0D
*.color13:      base0E
*.color14:      base0C
*.color15:      base07
*.color16:      base0A
";

/// Tomorrow, a light scheme, with Windows line endings.
const LIGHT: &str = "! Tomorrow\r\n\
*.foreground:  #4d4d4c\r\n\
*.background:  #ffffff\r\n\
*.cursorColor: #4d4d4c\r\n\
*.color0:      #000000\r\n\
*.color1:      #c82829\r\n\
*.color2:      #718c00\r\n\
*.color3:      #eab700\r\n\
*.color4:      #4271ae\r\n\
*.color5:      #8959a8\r\n\
*.color6:      #3e999f\r\n\
*.color7:      #ffffff\r\n\
*.color8:      #000000\r\n\
*.color9:      #c82829\r\n\
*.color10:     #718c00\r\n\
*.color11:     #eab700\r\n\
*.color12:     #4271ae\r\n\
*.color13:     #8959a8\r\n\
*.color14:     #3e999f\r\n\
*.color15:     #ffffff\r\n";

fn rgb(rgb: u32) -> ColorU {
    ColorU::from_u32((rgb << 8) | 0xFF)
}

#[test]
fn parses_define_variables_and_takes_the_last_value_of_a_key() {
    let scheme = parse_scheme("Base16 Default Dark", WITH_DEFINES).expect("the scheme parses");

    assert_eq!(scheme.name, "Base16 Default Dark");
    assert_eq!(scheme.foreground, rgb(0xd8d8d8));
    assert_eq!(scheme.background, rgb(0x181818));
    assert_eq!(scheme.cursor, Some(rgb(0xd8d8d8)));
    assert_eq!(scheme.colors[0], rgb(0x181818));
    assert_eq!(scheme.colors[1], rgb(0xab4642));
    assert_eq!(scheme.colors[8], rgb(0x585858));
    assert_eq!(scheme.colors[15], rgb(0xf8f8f8));
}

#[test]
fn parses_a_light_scheme_with_crlf_line_endings() {
    let scheme = parse_scheme("Tomorrow", LIGHT).expect("the scheme parses");

    assert_eq!(scheme.background, rgb(0xffffff));
    assert_eq!(scheme.foreground, rgb(0x4d4d4c));
    assert_eq!(scheme.colors[4], rgb(0x4271ae));
    assert!(!is_dark(scheme.background));
}

#[test]
fn reads_key_lines_without_a_colon() {
    let text = LIGHT.replace("*.color1:      #c82829", "*.color1       #c82829");
    let scheme = parse_scheme("Tomorrow", &text).expect("the scheme parses");

    assert_eq!(scheme.colors[1], rgb(0xc82829));
}

#[test]
fn a_scheme_missing_a_color_is_not_read() {
    let text = LIGHT.replace("*.color15:     #ffffff\r\n", "");
    assert_eq!(parse_scheme("Tomorrow", &text), None);

    let text = LIGHT.replace("#4271ae", "blue");
    assert_eq!(parse_scheme("Tomorrow", &text), None);
}

#[test]
fn a_missing_cursor_color_falls_back_to_the_foreground() {
    let text = LIGHT.replace("*.cursorColor: #4d4d4c\r\n", "");
    let scheme = parse_scheme("Tomorrow", &text).expect("the scheme parses");
    assert_eq!(scheme.cursor, None);

    let theme = theme_from_scheme(&scheme);
    assert_eq!(theme.cursor().into_solid(), rgb(0x4d4d4c));
}

#[test]
fn a_light_scheme_gives_a_light_theme() {
    let theme = theme_from_scheme(&parse_scheme("Tomorrow", LIGHT).unwrap());

    assert_eq!(theme.background().into_solid(), rgb(0xffffff));
    assert_eq!(theme.foreground().into_solid(), rgb(0x4d4d4c));
    assert_eq!(theme.inferred_color_scheme(), ColorScheme::DarkOnLight);
    assert_eq!(theme.details(), CustomDetails::lighter_details());
    assert_eq!(theme.name().as_deref(), Some("Tomorrow"));
}

#[test]
fn a_dark_scheme_gives_a_dark_theme_with_its_terminal_colors() {
    let scheme = parse_scheme("Base16 Default Dark", WITH_DEFINES).unwrap();
    let theme = theme_from_scheme(&scheme);

    assert_eq!(theme.inferred_color_scheme(), ColorScheme::LightOnDark);
    assert_eq!(theme.details(), CustomDetails::darker_details());
    let colors = theme.terminal_colors();
    assert_eq!(ColorU::from(colors.normal.red), rgb(0xab4642));
    assert_eq!(ColorU::from(colors.normal.white), rgb(0xd8d8d8));
    assert_eq!(ColorU::from(colors.bright.black), rgb(0x585858));
    assert_eq!(ColorU::from(colors.bright.white), rgb(0xf8f8f8));
    assert_eq!(theme.cursor().into_solid(), rgb(0xd8d8d8));
}

#[test]
fn the_accent_and_the_surfaces_are_the_ones_of_tabby_s_interface() {
    let scheme = schemes()
        .iter()
        .find(|scheme| scheme.name == "Tabby Default")
        .expect("a built-in scheme");
    let theme = theme_from_scheme(scheme);

    // Tabby's blue, and the background made darker in two steps and lighter in one.
    assert_eq!(theme.accent().into_solid(), rgb(0x5da9f6));
    assert_eq!(theme.surface_1().into_solid(), rgb(0x111111));
    assert_eq!(theme.surface_2().into_solid(), rgb(0x0d0d0d));
    assert_eq!(theme.surface_3().into_solid(), rgb(0x222222));
}

#[test]
fn a_colored_cursor_stays_the_cursor_and_not_the_accent() {
    let text = LIGHT.replace("*.cursorColor: #4d4d4c", "*.cursorColor: #f5871f");
    let scheme = parse_scheme("Tomorrow", &text).unwrap();
    let theme = theme_from_scheme(&scheme);

    assert_eq!(theme.cursor().into_solid(), rgb(0xf5871f));
    assert_ne!(theme.accent().into_solid(), rgb(0xf5871f));
}

#[test]
fn every_built_in_scheme_is_read() {
    assert_eq!(SchemeFiles::iter().count(), 193);
    assert_eq!(schemes().len(), 193);
    assert_eq!(schemes()[0].name, "Tabby Default");
    assert_eq!(schemes()[1].name, "Tabby Default Light");

    let names: Vec<&str> = schemes().iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"Melange Dark"));
    assert!(names.contains(&"Base16 Default Dark"));
    let rest = &names[2..];
    assert!(
        rest.windows(2)
            .all(|pair| pair[0].to_lowercase() <= pair[1].to_lowercase())
    );

    let light: Vec<&str> = schemes()
        .iter()
        .filter(|scheme| !is_dark(scheme.background))
        .map(|scheme| scheme.name.as_str())
        .collect();
    for name in [
        "Tabby Default Light",
        "Tomorrow",
        "Solarized Light",
        "Github",
    ] {
        assert!(light.contains(&name), "{name} should be a light scheme");
    }
}

#[test]
fn a_tabby_theme_is_stored_by_its_name_and_resolves_after_a_restart() {
    let kind = ThemeKind::Tabby("Tomorrow Night".to_string());

    let stored = kind.to_file_value();
    assert_eq!(stored, serde_json::json!({ "tabby": "Tomorrow Night" }));
    assert_eq!(ThemeKind::from_file_value(&stored), Some(kind.clone()));

    let serialized = serde_json::to_value(&kind).unwrap();
    assert_eq!(
        serde_json::from_value::<ThemeKind>(serialized).unwrap(),
        kind
    );

    // A new registry, as built when the app starts, resolves the stored kind.
    let theme = WarpThemeConfig::new().theme(&kind);
    let scheme = schemes()
        .iter()
        .find(|scheme| scheme.name == "Tomorrow Night")
        .unwrap();
    assert_eq!(theme.background().into_solid(), scheme.background);
    assert_eq!(theme.name().as_deref(), Some("Tomorrow Night"));
    assert_eq!(kind.to_string(), "Tomorrow Night");
}

#[test]
fn the_registry_lists_every_tabby_scheme_beside_the_built_in_themes() {
    let config = WarpThemeConfig::new();
    let tabby = config
        .theme_items()
        .filter(|(kind, _)| matches!(kind, ThemeKind::Tabby(_)))
        .count();
    assert_eq!(tabby, 193);
    assert!(
        config
            .theme_items()
            .any(|(kind, _)| *kind == ThemeKind::Dracula)
    );
    assert!(
        config
            .theme_items()
            .any(|(kind, _)| *kind == ThemeKind::Tabby("Dracula".to_string()))
    );
}
