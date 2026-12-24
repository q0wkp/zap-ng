// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warpui::{App, SingletonEntity};

use super::*;
use crate::test_util::settings::initialize_settings_for_tests;

#[test]
fn a_language_other_than_the_one_at_start_waits_for_a_restart() {
    let at_start = Some(Language::English);
    assert!(restart_pending(at_start, Language::SimplifiedChinese));
    assert!(restart_pending(at_start, Language::System));
}

#[test]
fn choosing_the_language_at_start_again_waits_for_nothing() {
    assert!(!restart_pending(Some(Language::English), Language::English));
    assert!(!restart_pending(Some(Language::System), Language::System));
}

#[test]
fn nothing_waits_before_the_language_at_start_is_known() {
    assert!(!restart_pending(None, Language::SimplifiedChinese));
}

#[test]
fn the_restart_notice_is_shown_by_default() {
    App::test((), |mut app| async move {
        initialize_settings_for_tests(&mut app);
        LanguageSettings::handle(&app).read(&app, |settings, _| {
            assert!(*settings.show_restart_notice);
        });
    });
}

#[test]
fn the_language_is_found_in_the_text_of_the_settings_file() {
    let chinese = "[appearance]\nlanguage = \"simplified_chinese\"\n";
    assert_eq!(language_in(chinese), Some("zh-CN"));
    for text in ["", "not [toml", "[appearance]\nlanguage = \"system\"\n"] {
        assert_eq!(language_in(text), None);
    }
    // That is where `zap-ng.toml` has it.
    let path = "appearance.language";
    assert!(crate::settings::zap_ng_file::ZAP_NG_SETTINGS.contains(&(path, path)));
}
