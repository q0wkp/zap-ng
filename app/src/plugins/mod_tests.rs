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
        with_enabled("", "import-zap", false).unwrap(),
        "[plugins.import-zap]\nenabled = false\n"
    );
    let text = "# mine\n[logging]\nmax_file_size_mb = 5\n\n[plugins.a]\nenabled = false # off\n\n\
                [plugins.a.config]\nkey = \"value\"\n";
    assert_eq!(
        with_enabled(text, "a", true).unwrap(),
        text.replace("enabled = false", "enabled = true")
    );
    let with_b = with_enabled(text, "b", true).unwrap();
    assert!(with_b.starts_with(text) && with_b.ends_with("[plugins.b]\nenabled = true\n"));
    with_enabled("plugins = 1\n", "a", true).unwrap_err();
    with_enabled("not toml [", "a", true).unwrap_err();
}

#[test]
fn plugins_are_described_in_the_interface_language() {
    let found = vec![
        plugin(
            "importer",
            "name = { en = \"Import\", zh-CN = \"导入\" }\ndescription = \"Copies.\"\n\
             wasm = \"p.wasm\"\nhooks = [\"import\"]\n\
             [[actions]]\nhook = \"import\"\ntitle = { en = \"Import…\", zh-CN = \"导入…\" }\n",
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
    let enabled = HashMap::from([("off".to_owned(), false)]);
    let described = describe(found, &enabled, &["zh-CN".to_owned(), "en".to_owned()]);

    let importer = &described[0];
    assert_eq!(
        (importer.name.as_str(), importer.description.as_str()),
        ("导入", "Copies.")
    );
    assert_eq!(importer.version, "1.2");
    assert!(importer.enabled && importer.not_loaded.is_none());
    assert_eq!(importer.actions[0].title, "导入…");
    assert_eq!(importer.actions[0].hook, "import");

    assert!(!described[1].enabled);
    assert_eq!(described[1].not_loaded, Some(SkipReason::Disabled));
    assert!(!described[2].enabled);
    assert_eq!(described[2].not_loaded, Some(SkipReason::Disabled));
    // The second plugin with an id is the one that is not loaded.
    assert_eq!(described[3].name, "Other");
    assert_eq!(described[3].not_loaded, Some(SkipReason::SameId));
}
