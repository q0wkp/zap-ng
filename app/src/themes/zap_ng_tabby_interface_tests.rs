// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::collections::HashMap;

use super::*;
use crate::themes::zap_ng_tabby::schemes;

/// What Tabby's own code gives every built-in scheme, written by
/// `script/tabby_interface_colors.js`: the scheme's name, the accent and the three surfaces.
const EXPECTED: &str = include_str!("zap_ng_tabby_interface_expected.tsv");

fn color(hex: &str) -> ColorU {
    let rgb = u32::from_str_radix(hex.strip_prefix('#').expect("a #rrggbb color"), 16)
        .expect("a #rrggbb color");
    ColorU::from_u32((rgb << 8) | 0xFF)
}

fn hex(color: ColorU) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

fn expected() -> HashMap<&'static str, InterfaceColors> {
    EXPECTED
        .lines()
        .map(|line| {
            let fields = line.split('\t').collect::<Vec<_>>();
            let [name, accent, surface_1, surface_2, surface_3] = fields[..] else {
                panic!("a line of five fields: {line:?}");
            };
            (
                name,
                InterfaceColors {
                    accent: color(accent),
                    surface_1: color(surface_1),
                    surface_2: color(surface_2),
                    surface_3: color(surface_3),
                },
            )
        })
        .collect()
}

fn of_scheme(name: &str) -> InterfaceColors {
    let scheme = schemes()
        .iter()
        .find(|scheme| scheme.name == name)
        .expect("a built-in scheme");
    interface_colors(scheme.background, scheme.foreground, scheme.colors[4])
}

#[test]
fn every_built_in_scheme_gets_the_colors_tabby_s_code_gives_it() {
    let expected = expected();
    assert_eq!(expected.len(), schemes().len());
    let different = schemes()
        .iter()
        .filter_map(|scheme| {
            let ours = interface_colors(scheme.background, scheme.foreground, scheme.colors[4]);
            let theirs = expected.get(scheme.name.as_str()).copied();
            (Some(ours) != theirs)
                .then(|| format!("{}: {ours:?}, expected {theirs:?}", scheme.name))
        })
        .collect::<Vec<_>>();
    assert!(different.is_empty(), "{}", different.join("\n"));
}

#[test]
fn a_dark_scheme_gets_tabby_s_blue_and_darker_surfaces() {
    let colors = of_scheme("Tabby Default");
    assert_eq!(hex(colors.accent), "#5da9f6");
    assert_eq!(hex(colors.surface_1), "#111111");
    assert_eq!(hex(colors.surface_2), "#0d0d0d");
    assert_eq!(hex(colors.surface_3), "#222222");
}

#[test]
fn a_light_scheme_gets_lighter_surfaces_and_a_darker_third() {
    let colors = of_scheme("Tabby Default Light");
    assert_eq!(hex(colors.accent), "#4271ae");
    assert_eq!(hex(colors.surface_1), "#ffffff");
    assert_eq!(hex(colors.surface_2), "#ffffff");
    assert_eq!(hex(colors.surface_3), "#d4dae0");
}

#[test]
fn a_black_background_takes_its_surfaces_from_the_foreground() {
    let scheme = schemes()
        .iter()
        .find(|scheme| scheme.name == "Homebrew")
        .expect("a built-in scheme");
    assert_eq!(hex(scheme.background), "#000000");
    let colors = of_scheme("Homebrew");
    for surface in [colors.surface_1, colors.surface_2, colors.surface_3] {
        assert!(distance(scheme.background, surface) > SAME_COLOR);
    }
}

#[test]
fn a_blue_too_close_to_the_background_is_moved_away_from_it() {
    for scheme in schemes() {
        let colors = interface_colors(scheme.background, scheme.foreground, scheme.colors[4]);
        let contrast = Rgb::from_color(colors.accent).contrast(Rgb::from_color(scheme.background));
        // Written out, a color loses up to half a step of each channel.
        assert!(
            contrast > ACCENT_CONTRAST - 0.1,
            "{}: {contrast}",
            scheme.name
        );
    }
    // In C64 the blue is the background itself.
    let c64 = of_scheme("C64");
    assert_eq!(hex(c64.accent), "#a297db");
}

#[test]
fn a_number_exactly_between_two_is_rounded_up_as_javascript_does() {
    assert_eq!(to_fixed_1(0.25), 0.3);
    assert_eq!(to_fixed_1(0.75), 0.8);
    assert_eq!(to_fixed_1(12.25), 12.3);
    assert_eq!(to_fixed_1(12.24), 12.2);
    assert_eq!(to_fixed_1(12.26), 12.3);
    assert_eq!(to_fixed_1(100.), 100.);
}
