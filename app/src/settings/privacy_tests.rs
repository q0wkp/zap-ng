use regex::Regex;
use secret_redaction::regexes::{
    ANTHROPIC_API_KEY, GENERIC_SK_API_KEY, GOOGLE_API_KEY, OPENAI_API_KEY,
    SUPERSEDED_DEFAULT_REGEXES,
};
use settings::{Setting, SettingsManager};
use warpui::{App, SingletonEntity};

use super::{
    CustomSecretRegex, CustomSecretRegexList, PrivacySettings, WarpDrivePrivacySettings,
    replace_superseded_default_regexes,
};
use crate::auth::AuthStateProvider;

const SUPERSEDED_OPENAI_API_KEY: &str = r"\bsk-[a-zA-Z0-9]{48}\b";
const SUPERSEDED_ANTHROPIC_API_KEY: &str = r"\bsk-ant-api\d{0,2}-[a-zA-Z0-9\-]{80,120}\b";
const SUPERSEDED_GENERIC_SK_API_KEY: &str = r"\bsk-[a-zA-Z0-9\-]{10,100}\b";

fn secret_regex(pattern: &str, name: Option<&str>) -> CustomSecretRegex {
    CustomSecretRegex {
        pattern: Regex::new(pattern).unwrap(),
        name: name.map(str::to_owned),
    }
}

/// The patterns and names of `regexes`, since `CustomSecretRegex` equality ignores names.
fn patterns_and_names(regexes: &[CustomSecretRegex]) -> Vec<(&str, Option<&str>)> {
    regexes
        .iter()
        .map(|regex| (regex.pattern.as_str(), regex.name.as_deref()))
        .collect()
}

/// A list as it was seeded before the API key defaults were replaced, with a pattern of the
/// user's own in the middle.
fn list_seeded_with_superseded_defaults() -> Vec<CustomSecretRegex> {
    vec![
        secret_regex(GOOGLE_API_KEY, Some("Google API Key")),
        secret_regex(SUPERSEDED_OPENAI_API_KEY, Some("OpenAI API Key")),
        secret_regex(r"\bmy-token-\d+\b", None),
        secret_regex(SUPERSEDED_ANTHROPIC_API_KEY, Some("Anthropic API Key")),
        secret_regex(SUPERSEDED_GENERIC_SK_API_KEY, Some("Generic SK API Key")),
    ]
}

fn updated_seeded_list() -> Vec<(&'static str, Option<&'static str>)> {
    vec![
        (GOOGLE_API_KEY, Some("Google API Key")),
        (OPENAI_API_KEY, Some("OpenAI API Key")),
        (r"\bmy-token-\d+\b", None),
        (ANTHROPIC_API_KEY, Some("Anthropic API Key")),
        (GENERIC_SK_API_KEY, Some("Generic SK API Key")),
    ]
}

fn initialize_app(app: &mut App) {
    app.add_singleton_model(|_| SettingsManager::default());
    app.update(crate::settings::init_and_register_user_preferences);
    app.add_singleton_model(|_| AuthStateProvider::new_for_test());
    WarpDrivePrivacySettings::register(app);
}

#[test]
fn superseded_defaults_are_replaced_in_place() {
    let updated = replace_superseded_default_regexes(&list_seeded_with_superseded_defaults())
        .expect("list holds superseded defaults");

    assert_eq!(patterns_and_names(&updated), updated_seeded_list());
    assert!(replace_superseded_default_regexes(&updated).is_none());
}

#[test]
fn every_superseded_default_is_replaced() {
    let seeded = SUPERSEDED_DEFAULT_REGEXES
        .iter()
        .map(|superseded| secret_regex(superseded.pattern, Some(superseded.name)))
        .collect::<Vec<_>>();

    let updated = replace_superseded_default_regexes(&seeded).expect("all are superseded");

    assert!(replace_superseded_default_regexes(&updated).is_none());
    for superseded in SUPERSEDED_DEFAULT_REGEXES {
        assert!(
            updated
                .iter()
                .any(|regex| regex.pattern.as_str() == superseded.replacement)
        );
    }
}

#[test]
fn renamed_or_edited_regexes_are_left_alone() {
    let list = vec![
        secret_regex(SUPERSEDED_OPENAI_API_KEY, Some("My OpenAI key")),
        secret_regex(SUPERSEDED_ANTHROPIC_API_KEY, None),
        secret_regex(r"\bsk-[a-zA-Z0-9\-]{10,90}\b", Some("Generic SK API Key")),
        secret_regex(GOOGLE_API_KEY, Some("Google API Key")),
    ];

    assert!(replace_superseded_default_regexes(&list).is_none());
}

#[test]
fn removed_defaults_are_not_restored() {
    let list = vec![
        secret_regex(GOOGLE_API_KEY, Some("Google API Key")),
        secret_regex(SUPERSEDED_OPENAI_API_KEY, Some("OpenAI API Key")),
    ];

    let updated = replace_superseded_default_regexes(&list).expect("list holds one");

    assert_eq!(
        patterns_and_names(&updated),
        vec![
            (GOOGLE_API_KEY, Some("Google API Key")),
            (OPENAI_API_KEY, Some("OpenAI API Key")),
        ]
    );
}

#[test]
fn superseded_default_is_dropped_when_its_replacement_is_in_the_list() {
    let list = vec![
        secret_regex(SUPERSEDED_OPENAI_API_KEY, Some("OpenAI API Key")),
        secret_regex(GOOGLE_API_KEY, Some("Google API Key")),
        secret_regex(OPENAI_API_KEY, Some("OpenAI API Key")),
        secret_regex(GENERIC_SK_API_KEY, Some("Any sk- key")),
        secret_regex(SUPERSEDED_GENERIC_SK_API_KEY, Some("Generic SK API Key")),
    ];

    let updated = replace_superseded_default_regexes(&list).expect("list holds two");

    assert_eq!(
        patterns_and_names(&updated),
        vec![
            (GOOGLE_API_KEY, Some("Google API Key")),
            (OPENAI_API_KEY, Some("OpenAI API Key")),
            (GENERIC_SK_API_KEY, Some("Any sk- key")),
        ]
    );
}

#[test]
fn repeated_superseded_default_is_replaced_once() {
    let list = vec![
        secret_regex(SUPERSEDED_OPENAI_API_KEY, Some("OpenAI API Key")),
        secret_regex(SUPERSEDED_OPENAI_API_KEY, Some("OpenAI API Key")),
    ];

    let updated = replace_superseded_default_regexes(&list).expect("list holds two");

    assert_eq!(
        patterns_and_names(&updated),
        vec![(OPENAI_API_KEY, Some("OpenAI API Key"))]
    );
}

#[test]
fn saved_superseded_defaults_are_updated_and_stored() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        app.update(|ctx| {
            CustomSecretRegexList::write_to_preferences(
                &list_seeded_with_superseded_defaults(),
                CustomSecretRegexList::preferences_for_setting(ctx),
            )
            .unwrap();
        });
        app.update(PrivacySettings::register_singleton);
        let privacy_settings = PrivacySettings::handle(&app);

        privacy_settings.update(&mut app, PrivacySettings::update_superseded_default_regexes);

        privacy_settings.read(&app, |settings, _| {
            assert_eq!(
                patterns_and_names(&settings.user_secret_regex_list),
                updated_seeded_list()
            );
        });
        app.update(|ctx| {
            let stored = CustomSecretRegexList::new_from_storage(ctx);
            assert_eq!(patterns_and_names(&stored), updated_seeded_list());
        });
    });
}

#[test]
fn superseded_defaults_set_after_startup_are_updated() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);
        app.update(PrivacySettings::register_singleton);
        let privacy_settings = PrivacySettings::handle(&app);

        privacy_settings.update(&mut app, |settings, ctx| {
            settings
                .user_secret_regex_list
                .set_value_from_cloud_sync(list_seeded_with_superseded_defaults(), ctx)
                .unwrap();
        });

        privacy_settings.read(&app, |settings, _| {
            assert_eq!(
                patterns_and_names(&settings.user_secret_regex_list),
                updated_seeded_list()
            );
        });
    });
}
