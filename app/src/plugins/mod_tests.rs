// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use zap_ng_plugin::Manifest;

use super::*;

fn plugin(id: &str, extra: &str, origin: Origin) -> Plugin {
    Plugin {
        manifest: Manifest::parse(&format!(
            "id = \"{id}\"\nversion = \"1.2\"\napi = \"0.1\"\n{extra}"
        ))
        .unwrap(),
        dir: PathBuf::from(id),
        origin,
    }
}

#[test]
fn turning_a_plugin_on_or_off_keeps_the_rest_of_the_file() {
    assert_eq!(
        with_value("", "import-zap", None, false).unwrap(),
        "[plugins.import-zap]\nenabled = false\n"
    );
    let text = "# mine\n[logging]\nmax_file_size_mb = 5\n\n[plugins.a]\nenabled = false # off\n\n\
                [plugins.a.config]\nkey = \"value\"\n";
    assert_eq!(
        with_value(text, "a", None, true).unwrap(),
        text.replace("enabled = false", "enabled = true")
    );
    let with_b = with_value(text, "b", None, true).unwrap();
    assert!(with_b.starts_with(text) && with_b.ends_with("[plugins.b]\nenabled = true\n"));
    // A setting of a plugin goes into its config table.
    assert_eq!(
        with_value("", "import-zap", Some("ask_to_import"), false).unwrap(),
        "[plugins.import-zap.config]\nask_to_import = false\n"
    );
    let with_setting = with_value(text, "a", Some("ask"), false).unwrap();
    assert_eq!(with_setting, format!("{text}ask = false\n"));
    assert_eq!(
        with_value(&with_setting, "a", Some("ask"), true).unwrap(),
        format!("{text}ask = true\n")
    );
    with_value("plugins = 1\n", "a", None, true).unwrap_err();
    with_value("not toml [", "a", None, true).unwrap_err();
}

#[test]
fn plugins_are_described_in_the_interface_language() {
    let found = vec![
        plugin(
            "importer",
            "name = { en = \"Import\", zh-CN = \"导入\" }\ndescription = \"Copies.\"\n\
             wasm = \"p.wasm\"\nhooks = [\"import\"]\n\
             [[actions]]\nhook = \"import\"\ntitle = { en = \"Import…\", zh-CN = \"导入…\" }\n\
             [[settings]]\nkey = \"ask_first\"\ndefault = true\ntitle = \"Ask first\"\n\
             [[settings]]\nkey = \"ask_again\"\ndefault = true\ntitle = { zh-CN = \"再问\" }\n",
            Origin::Bundled,
        ),
        plugin("off", "name = \"Off\"\n", Origin::User),
        plugin(
            "opt-in",
            "name = \"Opt\"\nenabled_by_default = false\n",
            Origin::User,
        ),
        plugin("importer", "name = \"Other\"\n", Origin::User),
    ];
    let settings = PluginSettings {
        enabled: HashMap::from([("off".to_owned(), false)]),
        config: HashMap::from([("importer".to_owned(), "ask_again = false\n".to_owned())]),
    };
    let described = describe(found, &settings, &["zh-CN".to_owned(), "en".to_owned()]);

    let importer = &described[0];
    assert_eq!(
        (importer.name.as_str(), importer.description.as_str()),
        ("导入", "Copies.")
    );
    assert_eq!(importer.version, "1.2");
    assert!(importer.enabled && importer.not_loaded.is_none());
    assert_eq!(importer.actions[0].title, "导入…");
    assert_eq!(importer.actions[0].hook, "import");
    // A setting holds what the user set, or else its default.
    let asks: Vec<(&str, &str, bool)> = importer
        .settings
        .iter()
        .map(|setting| {
            (
                setting.key.as_str(),
                setting.title.as_str(),
                setting.enabled,
            )
        })
        .collect();
    assert_eq!(
        asks,
        [
            ("ask_first", "Ask first", true),
            ("ask_again", "再问", false)
        ]
    );

    assert!(!described[1].enabled);
    assert_eq!(described[1].not_loaded, Some(SkipReason::Disabled));
    assert!(!described[2].enabled);
    assert_eq!(described[2].not_loaded, Some(SkipReason::Disabled));
    // The second plugin with an id is the one that is not loaded.
    assert_eq!(described[3].name, "Other");
    assert_eq!(described[3].not_loaded, Some(SkipReason::SameId));
}
