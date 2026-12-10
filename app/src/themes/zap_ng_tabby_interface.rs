// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The interface colors of a Tabby color scheme, derived as Tabby's "Follow the color scheme"
//! theme derives them (`applyThemeVariables` in Tabby's `themes.service.ts`): the accent is
//! the scheme's blue, and the surfaces are the background made "more" (darker in a dark
//! scheme, lighter in a light one) in two steps, with Tabby's secondary color, the background
//! made "less", for what stands out most.
//!
//! Tabby's interface tolerates what ZapNG's does not, so two cases are corrected, each with
//! Tabby's own arithmetic:
//! - A blue too close to the background (in C64 they are one color) would hide the focus
//!   rings and selection marks drawn in the accent: below [`ACCENT_CONTRAST`] its lightness
//!   is stepped away from the background's as Tabby's `ensureContrast` does for text.
//! - A black background cannot be darkened nor a white one lightened, which leaves panels,
//!   menus and the active tab the color of the background: surfaces that come out within
//!   [`SAME_COLOR`] of it are replaced with the background mixed with the foreground, at the
//!   weights of Tabby's `--theme-bg-less` variables (4% and 8%, and 12% for the third).
//!
//! The arithmetic follows the `color` package Tabby uses (4.2.3) to the rounding, since Tabby
//! passes its colors on as CSS strings: an HSL color is rounded to one decimal each time it
//! is written out. The parts translated from Tabby, `color` and `color-convert` are marked
//! as snippets. `script/tabby_interface_colors.js` computes the same with Tabby's code on
//! that package, and the test compares every built-in scheme with its output.

use pathfinder_color::ColorU;

/// The least contrast between the accent and the background: WCAG 2.1's 3:1 for the graphics
/// of interface components (success criterion 1.4.11).
const ACCENT_CONTRAST: f64 = 3.;
/// Colors whose channels differ by no more than this cannot be told apart.
const SAME_COLOR: u8 = 4;

/// What a Tabby scheme gives the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterfaceColors {
    pub accent: ColorU,
    /// Panels, lists and menus (Tabby's `--theme-bg-more`).
    pub surface_1: ColorU,
    /// What stands out from them, as Tabby's tab bar and inputs do (`--theme-bg-more-2`).
    pub surface_2: ColorU,
    /// What stands out most, as Tabby's secondary buttons do (`--theme-secondary`).
    pub surface_3: ColorU,
}

/// The interface colors of a scheme with this background, foreground and blue (`color4`).
pub fn interface_colors(background: ColorU, foreground: ColorU, blue: ColorU) -> InterfaceColors {
    let background_rgb = Rgb::from_color(background);
    let foreground_rgb = Rgb::from_color(foreground);
    let is_dark = background_rgb.luminosity() < foreground_rgb.luminosity();
    // Tabby's `more` and `less`: away from the foreground and towards it.
    let more =
        |color: Hsl, factor: f64| color.scale_lightness(if is_dark { -factor } else { factor });
    let less =
        |color: Hsl, factor: f64| color.scale_lightness(if is_dark { factor } else { -factor });
    let mix = |weight: f64| {
        background_rgb
            .mix(foreground_rgb, weight)
            .written()
            .to_color()
    };

    let background_more = more(background_rgb.to_hsl(), 0.25).written();
    let background_more_2 = more(background_more, 0.25).written();
    let secondary = less(background_rgb.to_hsl(), if is_dark { 0.5 } else { 0.125 }).written();

    let blue_rgb = Rgb::from_color(blue);
    let accent = if blue_rgb.contrast(background_rgb) < ACCENT_CONTRAST {
        // Tabby compares against the background taken through HSL.
        let against = background_rgb.to_hsl().to_rgb();
        ensure_contrast(blue_rgb.to_hsl(), against)
            .written()
            .to_color()
    } else {
        blue
    };

    let flat = distance(background, background_more_2.to_color()) <= SAME_COLOR;
    let (surface_1, surface_2) = if flat {
        (mix(0.04), mix(0.08))
    } else {
        (background_more.to_color(), background_more_2.to_color())
    };
    let surface_3 = if distance(background, secondary.to_color()) <= SAME_COLOR {
        mix(0.12)
    } else {
        secondary.to_color()
    };

    InterfaceColors {
        accent,
        surface_1,
        surface_2,
        surface_3,
    }
}

/// The largest difference between two colors' channels.
fn distance(a: ColorU, b: ColorU) -> u8 {
    a.r.abs_diff(b.r)
        .max(a.g.abs_diff(b.g))
        .max(a.b.abs_diff(b.b))
}

// SPDX-SnippetBegin
// SPDX-SnippetCopyrightText: Copyright (c) 2017 Tabby Developers
// SPDX-License-Identifier: MIT
/// Tabby's `ensureContrast`: `color` with its lightness stepped up or down until it reaches
/// [`ACCENT_CONTRAST`] against `against`, whichever direction ends with more contrast.
fn ensure_contrast(color: Hsl, against: Rgb) -> Hsl {
    let up = increase_contrast(color, against, 1.1);
    let down = increase_contrast(color, against, 0.9);
    if up.to_rgb().contrast(against) > down.to_rgb().contrast(against) {
        up
    } else {
        down
    }
}

/// Tabby's `increaseContrast`.
fn increase_contrast(mut color: Hsl, against: Rgb, step: f64) -> Hsl {
    let mut lightness = color.l.clamp(0., 100.).max(0.01);
    color.l = lightness.clamp(0., 100.);
    while (step < 1. && lightness > 1. || step > 1. && lightness < 99.)
        && color.to_rgb().contrast(against) < ACCENT_CONTRAST
    {
        lightness *= step;
        color.l = lightness.clamp(0., 100.);
    }
    color
}
// SPDX-SnippetEnd

/// A color as red, green and blue from 0 to 255, not rounded.
#[derive(Clone, Copy, Debug)]
struct Rgb {
    r: f64,
    g: f64,
    b: f64,
}

impl Rgb {
    fn from_color(color: ColorU) -> Self {
        Self {
            r: color.r.into(),
            g: color.g.into(),
            b: color.b.into(),
        }
    }

    /// The color a reader of its CSS string gets: `rgb()` holds whole numbers, each channel
    /// rounded to one decimal and then to the nearest whole.
    fn written(self) -> Self {
        let write = |channel: f64| (to_fixed_1(channel) + 0.5).floor();
        Self {
            r: write(self.r),
            g: write(self.g),
            b: write(self.b),
        }
    }

    /// The nearest color with whole channels.
    fn to_color(self) -> ColorU {
        let channel = |value: f64| value.round().clamp(0., 255.) as u8;
        ColorU::new(channel(self.r), channel(self.g), channel(self.b), 255)
    }

    // SPDX-SnippetBegin
    // SPDX-SnippetCopyrightText: Copyright (c) 2012 Heather Arthur
    // SPDX-License-Identifier: MIT
    /// The WCAG relative luminance.
    fn luminosity(self) -> f64 {
        let linear = |channel: f64| {
            let channel = channel / 255.;
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// The WCAG contrast ratio.
    fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminosity(), other.luminosity());
        if a > b {
            (a + 0.05) / (b + 0.05)
        } else {
            (b + 0.05) / (a + 0.05)
        }
    }

    /// This color with `weight` of `other` mixed in, the weights computed as the `color`
    /// package computes them for two opaque colors.
    fn mix(self, other: Self, weight: f64) -> Self {
        let others_weight = ((2. * weight - 1.) + 1.) / 2.;
        let own_weight = 1. - others_weight;
        let mix = |own: f64, others: f64| others_weight * others + own_weight * own;
        Self {
            r: mix(self.r, other.r),
            g: mix(self.g, other.g),
            b: mix(self.b, other.b),
        }
    }
    // SPDX-SnippetEnd

    // SPDX-SnippetBegin
    // SPDX-SnippetCopyrightText: Copyright (c) 2011-2016 Heather Arthur <fayearthur@gmail.com>
    // SPDX-License-Identifier: MIT
    fn to_hsl(self) -> Hsl {
        let (r, g, b) = (self.r / 255., self.g / 255., self.b / 255.);
        let min = r.min(g).min(b);
        let max = r.max(g).max(b);
        let delta = max - min;
        let h = if max == min {
            0.
        } else if r == max {
            (g - b) / delta
        } else if g == max {
            2. + (b - r) / delta
        } else {
            4. + (r - g) / delta
        };
        let mut h = (h * 60.).min(360.);
        if h < 0. {
            h += 360.;
        }
        let l = (min + max) / 2.;
        let s = if max == min {
            0.
        } else if l <= 0.5 {
            delta / (max + min)
        } else {
            delta / (2. - max - min)
        };
        Hsl {
            h,
            s: s * 100.,
            l: l * 100.,
        }
    }
    // SPDX-SnippetEnd
}

/// A color as hue in degrees and saturation and lightness in percent.
#[derive(Clone, Copy, Debug)]
struct Hsl {
    h: f64,
    s: f64,
    l: f64,
}

impl Hsl {
    /// The color with its lightness changed by `factor` of itself, as `lighten` and `darken`
    /// do; it may leave the range until the color is written out.
    fn scale_lightness(mut self, factor: f64) -> Self {
        self.l += self.l * factor;
        self
    }

    /// The color a reader of its CSS string gets: each value rounded to one decimal, the
    /// hue taken around the circle and the others held between 0 and 100.
    fn written(self) -> Self {
        Self {
            h: (to_fixed_1(self.h) % 360. + 360.) % 360.,
            s: to_fixed_1(self.s).clamp(0., 100.),
            l: to_fixed_1(self.l).clamp(0., 100.),
        }
    }

    // SPDX-SnippetBegin
    // SPDX-SnippetCopyrightText: Copyright (c) 2011-2016 Heather Arthur <fayearthur@gmail.com>
    // SPDX-License-Identifier: MIT
    fn to_rgb(self) -> Rgb {
        let h = self.h / 360.;
        let s = self.s / 100.;
        let l = self.l / 100.;
        if s == 0. {
            let value = l * 255.;
            return Rgb {
                r: value,
                g: value,
                b: value,
            };
        }
        let t2 = if l < 0.5 { l * (1. + s) } else { l + s - l * s };
        let t1 = 2. * l - t2;
        let channel = |index: f64| {
            let mut t3 = h + 1. / 3. * -(index - 1.);
            if t3 < 0. {
                t3 += 1.;
            }
            if t3 > 1. {
                t3 -= 1.;
            }
            let value = if 6. * t3 < 1. {
                t1 + (t2 - t1) * 6. * t3
            } else if 2. * t3 < 1. {
                t2
            } else if 3. * t3 < 2. {
                t1 + (t2 - t1) * (2. / 3. - t3) * 6.
            } else {
                t1
            };
            value * 255.
        };
        Rgb {
            r: channel(0.),
            g: channel(1.),
            b: channel(2.),
        }
    }
    // SPDX-SnippetEnd

    fn to_color(self) -> ColorU {
        self.to_rgb().to_color()
    }
}

/// JavaScript's `Number(value.toFixed(1))` for a value that is not negative: the nearest
/// number with one decimal, the larger of the two where `value` lies exactly between them
/// (Rust's formatting takes the even one there).
fn to_fixed_1(value: f64) -> f64 {
    // Only a multiple of a quarter can lie exactly between two such numbers, and it does
    // when it is an odd one.
    let quarters = value * 4.;
    if quarters.fract() == 0. && quarters % 2. != 0. {
        return (value * 10.).ceil() / 10.;
    }
    format!("{value:.1}")
        .parse()
        .expect("a formatted number parses")
}

#[cfg(test)]
#[path = "zap_ng_tabby_interface_tests.rs"]
mod tests;
