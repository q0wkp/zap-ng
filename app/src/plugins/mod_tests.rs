// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use zap_ng_plugin::Manifest;

use super::*;

pub(super) fn plugin(id: &str, extra: &str, origin: Origin) -> Plugin {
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
fn a_memory_limit_is_kept_beside_the_plugins_own_table() {
    let limit_in = |text: &str| {
        let settings = PluginSettings::of(&text.parse().unwrap());
        (
            settings.memory_limit("a"),
            settings.config.get("a").cloned(),
        )
    };
    let set = |text: &str, limit: Option<&str>| {
        with_memory_limit(text, "a", limit.map(|limit| limit.parse().unwrap())).unwrap()
    };
    assert_eq!(limit_in(""), (None, None));
    let limited = set("", Some("1.5 GB"));
    assert_eq!(limited, "[plugins.a]\nmemory_limit = \"1.5 GB\"\n");
    assert_eq!(limit_in(&limited), (Some(3 << 29), None));
    // Taken away it leaves nothing.
    assert_eq!(set(&limited, None), "");

    // The plugin may have a setting of that name itself.
    let text = "# mine\n[plugins.a.config]\nmemory_limit = true\n\n[plugins.b]\nenabled = false\n";
    let limited = set(text, Some("64 MB"));
    assert_eq!(
        limit_in(&limited),
        (Some(64 << 20), Some("memory_limit = true\n".to_owned()))
    );
    // Turning the plugin off and on keeps it.
    let off = with_value(&limited, "a", None, false).unwrap();
    let on = with_value(&off, "a", None, true).unwrap();
    assert_eq!(limit_in(&off).0, Some(64 << 20));
    assert_eq!(limit_in(&on).0, Some(64 << 20));
    assert_eq!(limit_in(&set(&on, Some("2 GB"))).0, Some(2 << 30));

    // What is not there is not taken away, and what is beside it stays.
    assert_eq!(set(text, None), text);
    assert_eq!(set("[plugins.b]\n", None), "[plugins.b]\n");
    assert_eq!(
        set(
            "[plugins.a]\nenabled = false\nmemory_limit = \"1 GB\"\n",
            None
        ),
        "[plugins.a]\nenabled = false\n"
    );
    // What is no amount, or no text, limits nothing.
    for value in ["\"lots\"", "\"5 GB\"", "512"] {
        assert_eq!(
            limit_in(&format!("[plugins.a]\nmemory_limit = {value}\n")).0,
            None
        );
    }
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
        memory_limits: HashMap::from([("importer".to_owned(), MemoryLimit::DEFAULT)]),
    };
    let described = describe(found, &settings, &["zh-CN".to_owned(), "en".to_owned()]);

    let importer = &described[0];
    assert_eq!(
        (importer.name.as_str(), importer.description.as_str()),
        ("导入", "Copies.")
    );
    assert_eq!(importer.version, "1.2");
    assert!(importer.enabled && importer.not_loaded.is_none());
    assert_eq!(importer.memory_limit, Some(MemoryLimit::DEFAULT));
    assert_eq!(described[1].memory_limit, None);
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
