// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use settings::Setting as _;
use warpui_extras::user_preferences::toml_backed::TomlBackedUserPreferences;

use super::*;

/// The proxy mode the application starts with when the settings file holds `contents`.
fn mode_from_file(contents: &str) -> ProxyMode {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("settings.toml");
    std::fs::write(&path, contents).expect("write the settings file");
    let (preferences, error) = TomlBackedUserPreferences::new(path);
    assert!(error.is_none());
    *ProxyModeSetting::new(ProxyModeSetting::read_from_preferences(&preferences)).value()
}

#[test]
fn the_proxy_mode_is_system_until_one_is_chosen() {
    assert_eq!(ProxyMode::default(), ProxyMode::System);
    assert_eq!(mode_from_file(""), ProxyMode::System);
}

#[test]
fn a_stored_proxy_mode_is_kept() {
    for (stored, mode) in [
        ("off", ProxyMode::Off),
        ("system", ProxyMode::System),
        ("custom", ProxyMode::Custom),
    ] {
        let contents = format!("[network]\nproxy_mode = \"{stored}\"\n");
        assert_eq!(mode_from_file(&contents), mode, "{stored}");
    }
}

#[test]
fn every_chosen_proxy_mode_is_written_the_default_too() {
    for mode in [ProxyMode::Off, ProxyMode::System, ProxyMode::Custom] {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("settings.toml");
        let (preferences, _) = TomlBackedUserPreferences::new(path.clone());
        assert!(
            ProxyModeSetting::write_to_preferences(&mode, &preferences).expect("store the mode")
        );
        let written = std::fs::read_to_string(&path).expect("the settings file");
        assert_eq!(mode_from_file(&written), mode, "{written}");
        assert!(written.contains("proxy_mode"), "{written}");
    }
}
