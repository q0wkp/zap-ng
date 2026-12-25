use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

const SETTINGS: &str = ".gemini/antigravity-cli/settings.json";

fn env_with_key(key: &str) -> HashMap<OsString, OsString> {
    HashMap::from([(OsString::from(GEMINI_API_KEY_ENV), OsString::from(key))])
}

#[test]
fn a_cli_without_settings_is_set_up_for_the_key() {
    let home = TempDir::new().unwrap();

    prepare_antigravity_environment_config(home.path(), &env_with_key("key")).unwrap();

    let settings: Value =
        serde_json::from_slice(&fs::read(home.path().join(SETTINGS)).unwrap()).unwrap();
    assert_eq!(settings, json!({"modelProvider": "gemini"}));
}

#[test]
fn existing_settings_are_left_untouched() {
    for existing in [
        r#"{"theme": "dark", "modelProvider": "vertex"}"#,
        r#"{"modelProvider": ""}"#,
        r#"{ "theme": "dark" }"#,
        "",
        "not json",
    ] {
        let home = TempDir::new().unwrap();
        let settings_path = home.path().join(SETTINGS);
        fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
        fs::write(&settings_path, existing).unwrap();

        prepare_antigravity_environment_config(home.path(), &env_with_key("key")).unwrap();

        assert_eq!(fs::read_to_string(&settings_path).unwrap(), existing);
    }
}

#[test]
fn nothing_is_written_when_the_run_has_an_empty_key() {
    let home = TempDir::new().unwrap();

    // The run's own variable wins over an inherited one, so this holds whatever the test inherits.
    prepare_antigravity_environment_config(home.path(), &env_with_key("")).unwrap();

    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn the_key_is_found_in_the_run_or_the_inherited_environment() {
    let none = HashMap::new();
    assert!(!has_gemini_api_key(&none, None));
    assert!(!has_gemini_api_key(&none, Some(OsStr::new(""))));
    assert!(has_gemini_api_key(&none, Some(OsStr::new("key"))));
    assert!(has_gemini_api_key(&env_with_key("key"), None));
}
