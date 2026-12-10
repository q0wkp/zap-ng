// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use settings::Setting;
use warp::integration_testing::input::input_contains_string;
use warp::integration_testing::settings::{open_settings_page, type_settings_search};
use warp::integration_testing::step::new_step_with_default_assertions;
use warp::integration_testing::terminal::util::ExpectedExitStatus;
use warp::integration_testing::terminal::{
    clear_blocklist_to_remove_bootstrapped_blocks, execute_command_for_single_terminal_in_tab,
    wait_until_bootstrapped_single_pane_for_tab,
};
use warp::settings::FontSettings;
use warp::settings_view::SettingsSection;
use warp_core::ui::appearance::Appearance;
use warpui_core::fonts::{Properties, Weight};
use warpui_core::integration::TestStep;
use warpui_core::{SingletonEntity, async_assert};

use crate::Builder;

/// A Latin font and a Chinese font that look clearly different from each other and from the
/// system's own fallback for Chinese (a sans serif): Courier New is a slab serif, Songti SC a
/// Song (Ming) face with serifs. Both come with macOS.
const TERMINAL_FONT: &str = "Courier New";
const CHINESE_FONT: &str = "Songti SC";
const MISSING_FONT: &str = "ZapNG Test Font That Is Not Installed";

fn set_fonts(description: &'static str, fallback_fonts: &'static [&'static str]) -> TestStep {
    TestStep::new(description).with_action(move |app, _, _| {
        FontSettings::handle(app).update(app, |settings, ctx| {
            settings
                .monospace_font_name
                .set_value(TERMINAL_FONT.to_owned(), ctx)
                .expect("terminal font should be set");
            settings
                .monospace_fallback_font_names
                .set_value(
                    fallback_fonts
                        .iter()
                        .map(|name| (*name).to_owned())
                        .collect(),
                    ctx,
                )
                .expect("fallback fonts should be set");
        });
    })
}

/// Courier New has no Chinese and Songti SC has, so the screenshots tell the two apart.
fn assert_font_coverage() -> TestStep {
    new_step_with_default_assertions("Courier New lacks Chinese, Songti SC has it").add_assertion(
        |app, _| {
            let coverage = Appearance::handle(app).read(app, |_, ctx| {
                let cache = ctx.font_cache();
                [TERMINAL_FONT, CHINESE_FONT].map(|name| {
                    cache.family_id_for_name(name).map(|family| {
                        [Weight::Normal, Weight::Bold].map(|weight| {
                            let font = cache.select_font(family, Properties::default().weight(weight));
                            // A glyph of another font is the cache's fallback, not the font's own.
                            cache
                                .glyph_for_char(font, '中', false)
                                .is_some_and(|(_, glyph_font)| glyph_font == font)
                        })
                    })
                })
            });
            async_assert!(
                coverage == [Some([false, false]), Some([true, true])],
                "coverage of '中' (regular, bold) in [{TERMINAL_FONT}, {CHINESE_FONT}] was {coverage:?}"
            )
        },
    )
}

fn assert_fallback_families(expected: &'static [&'static str]) -> TestStep {
    new_step_with_default_assertions("The terminal uses the installed fallback fonts in order")
        .add_assertion(move |app, _| {
            let families = Appearance::handle(app).read(app, |appearance, ctx| {
                appearance
                    .terminal_fallback_font_families()
                    .iter()
                    .map(|family| ctx.font_cache().load_family_name_from_id(*family))
                    .collect::<Vec<_>>()
            });
            let expected = expected
                .iter()
                .map(|name| Some((*name).to_owned()))
                .collect::<Vec<_>>();
            async_assert!(
                families == expected,
                "fallback families should be {expected:?}, were {families:?}"
            )
        })
}

/// A line mixing ASCII and Chinese is drawn with the terminal font for the ASCII and with the
/// first fallback font that has them for the Chinese characters; a fallback font that is not
/// installed is skipped and shown as missing in the settings. Screenshots:
/// `system_fallback.png` (no fallback fonts: the system draws the Chinese), `fallback_font.png`
/// (the Chinese in Songti SC) and `settings.png` (the list on the Appearance page).
pub fn test_terminal_fallback_fonts() -> Builder {
    // The integration binary does not load the texts itself; the settings screenshot shows them.
    warp::i18n::init(Some("en"));
    Builder::new()
        .with_real_display()
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(clear_blocklist_to_remove_bootstrapped_blocks())
        .with_step(set_fonts("Use Courier New without fallback fonts", &[]))
        .with_step(assert_fallback_families(&[]))
        .with_step(execute_command_for_single_terminal_in_tab(
            0,
            "echo 'ASCII text 中文字体 mixed 汉字 line'".to_owned(),
            ExpectedExitStatus::Success,
            (),
        ))
        .with_step(
            TestStep::new("Screenshot without fallback fonts")
                .with_take_screenshot("system_fallback.png"),
        )
        .with_step(set_fonts(
            "Add a missing font and Songti SC as fallback fonts",
            &[MISSING_FONT, CHINESE_FONT],
        ))
        .with_step(assert_fallback_families(&[CHINESE_FONT]))
        .with_step(assert_font_coverage())
        .with_step(execute_command_for_single_terminal_in_tab(
            0,
            "echo 'ASCII text 中文字体 mixed 汉字 line'".to_owned(),
            ExpectedExitStatus::Success,
            (),
        ))
        .with_step(
            TestStep::new("Screenshot with Songti SC").with_take_screenshot("fallback_font.png"),
        )
        .with_step(open_settings_page(SettingsSection::Appearance))
        .with_step(type_settings_search("fallback"))
        .with_step(TestStep::new("Screenshot of the settings").with_take_screenshot("settings.png"))
        .with_step(
            new_step_with_default_assertions("The settings keep the list as written")
                .add_assertion(|app, _| {
                    let names = FontSettings::handle(app).read(app, |settings, _| {
                        settings.monospace_fallback_font_names.value().clone()
                    });
                    async_assert!(
                        names == [MISSING_FONT, CHINESE_FONT],
                        "fallback font names were {names:?}"
                    )
                }),
        )
}

/// The mixed line typed into the command input.
const INPUT_LINE: &str = "ASCII text 中文字体 mixed 汉字 line";

/// The command input, set in the terminal font, takes the terminal's fallback fonts too: the
/// ASCII stays in the terminal font and the Chinese goes to the first fallback font that has it,
/// and a change to the list redraws the typed text at once. Screenshots:
/// `input_system_fallback.png` (no fallback fonts: the system draws the Chinese) and
/// `input_fallback_font.png` (the Chinese in Songti SC).
pub fn test_input_fallback_fonts() -> Builder {
    Builder::new()
        .with_real_display()
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(clear_blocklist_to_remove_bootstrapped_blocks())
        .with_step(set_fonts("Use Courier New without fallback fonts", &[]))
        .with_step(assert_fallback_families(&[]))
        .with_step(
            new_step_with_default_assertions("Type a mixed line into the input")
                .with_typed_characters(&[INPUT_LINE])
                .add_named_assertion(
                    "The input holds the line",
                    input_contains_string(0, INPUT_LINE.to_owned()),
                ),
        )
        .with_step(
            TestStep::new("Screenshot of the input without fallback fonts")
                .with_take_screenshot("input_system_fallback.png"),
        )
        .with_step(set_fonts(
            "Add a missing font and Songti SC as fallback fonts",
            &[MISSING_FONT, CHINESE_FONT],
        ))
        .with_step(assert_fallback_families(&[CHINESE_FONT]))
        .with_step(assert_font_coverage())
        .with_step(
            new_step_with_default_assertions("The input still holds the line").add_named_assertion(
                "The input holds the line",
                input_contains_string(0, INPUT_LINE.to_owned()),
            ),
        )
        .with_step(
            TestStep::new("Screenshot of the input with Songti SC")
                .with_take_screenshot("input_fallback_font.png"),
        )
}

fn set_ui_fallback_fonts(
    description: &'static str,
    fallback_fonts: &'static [&'static str],
) -> TestStep {
    TestStep::new(description).with_action(move |app, _, _| {
        FontSettings::handle(app).update(app, |settings, ctx| {
            settings
                .ui_fallback_font_names
                .set_value(
                    fallback_fonts
                        .iter()
                        .map(|name| (*name).to_owned())
                        .collect(),
                    ctx,
                )
                .expect("UI fallback fonts should be set");
        });
    })
}

/// The interface text, set in the UI font (the bundled Roboto, which has no Chinese), takes the
/// UI font's own fallback list: with the texts in Simplified Chinese, the labels on the
/// Appearance page mix ASCII ("UI") and Chinese, and the Chinese is drawn with the first listed
/// font that has it, at once when the list changes. Screenshots: `ui_system_fallback.png` (no UI
/// fallback fonts: the system draws the Chinese) and `ui_fallback_font.png` (the Chinese in
/// Songti SC, the missing font marked as not installed).
pub fn test_ui_fallback_fonts() -> Builder {
    warp::i18n::init(Some("zh-CN"));
    Builder::new()
        .with_real_display()
        .with_step(wait_until_bootstrapped_single_pane_for_tab(0))
        .with_step(set_fonts("Use Courier New without fallback fonts", &[]))
        .with_step(set_ui_fallback_fonts("No UI fallback fonts", &[]))
        .with_step(open_settings_page(SettingsSection::Appearance))
        .with_step(type_settings_search("font"))
        .with_step(
            TestStep::new("Screenshot of the settings without UI fallback fonts")
                .with_take_screenshot("ui_system_fallback.png"),
        )
        .with_step(set_ui_fallback_fonts(
            "Add a missing font and Songti SC as UI fallback fonts",
            &[MISSING_FONT, CHINESE_FONT],
        ))
        .with_step(assert_font_coverage())
        .with_step(
            new_step_with_default_assertions("The settings keep the UI list as written")
                .add_assertion(|app, _| {
                    let names = FontSettings::handle(app).read(app, |settings, _| {
                        settings.ui_fallback_font_names.value().clone()
                    });
                    async_assert!(
                        names == [MISSING_FONT, CHINESE_FONT],
                        "UI fallback font names were {names:?}"
                    )
                }),
        )
        .with_step(
            TestStep::new("Screenshot of the settings with Songti SC")
                .with_take_screenshot("ui_fallback_font.png"),
        )
}
