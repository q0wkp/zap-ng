// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

const MINIMAL: &str = "id = \"demo\"\nname = \"Demo\"\nversion = \"1.0.0\"\napi = \"0.1\"\n";

#[test]
fn minimal_manifest_gets_the_defaults() {
    let manifest = Manifest::parse(MINIMAL).unwrap();
    assert_eq!(manifest.id, "demo");
    assert!(manifest.enabled_by_default);
    assert!(manifest.capabilities.is_empty());
    assert_eq!(manifest.wasm, None);
}

#[test]
fn manifest_with_everything() {
    let manifest = Manifest::parse(&format!(
        "{MINIMAL}wasm = \"plugin.wasm\"\nhooks = [\"first-run\"]\nprovides = [\"runtime:python\"]\n\
         requires = [\"runtime:wasi\"]\nenabled_by_default = false\n\
         [capabilities]\nread = [\".zap\"]\nwrite = [\".zap-ng\"]\nsecrets = true\n\
         config_files = [\"first-run\"]\n"
    ))
    .unwrap();
    assert_eq!(manifest.hooks, ["first-run"]);
    assert_eq!(manifest.capabilities.read, [".zap"]);
    assert_eq!(manifest.capabilities.config_files, ["first-run"]);
    assert!(manifest.capabilities.secrets && !manifest.enabled_by_default);
}

#[test]
fn bad_manifests_are_refused() {
    for (text, expected) in [
        (MINIMAL.replace("demo", "De mo"), "lowercase"),
        (MINIMAL.replace("0.1", "9.0"), "plugin interface"),
        (
            format!("{MINIMAL}wasm = \"../x.wasm\"\n"),
            "inside the plugin",
        ),
        (format!("{MINIMAL}hooks = [\"first-run\"]\n"), "need a wasm"),
        (
            format!("{MINIMAL}[capabilities]\nread = [\"/etc\"]\n"),
            "inside the home",
        ),
        (
            format!("{MINIMAL}[capabilities]\nwrite = [\"a/../../b\"]\n"),
            "inside the home",
        ),
        (
            format!("{MINIMAL}[capabilities]\nconfig_files = [\"first-run\"]\n"),
            "a hook not listed",
        ),
        (format!("{MINIMAL}surprise = 1\n"), "unknown field"),
        (MINIMAL.replace("Demo", ""), "name must not be empty"),
        (
            format!("{MINIMAL}[[settings]]\nkey = \"Ask\"\ndefault = true\ntitle = \"Ask\"\n"),
            "lowercase letters, digits and underscores",
        ),
        (
            format!(
                "{MINIMAL}[[settings]]\nkey = \"ask\"\ndefault = true\ntitle = \"Ask\"\n\
                 [[settings]]\nkey = \"ask\"\ndefault = false\ntitle = \"Ask\"\n"
            ),
            "listed twice",
        ),
        (
            format!("{MINIMAL}[[settings]]\nkey = \"ask\"\ndefault = true\ntitle = \"\"\n"),
            "no title",
        ),
        (
            format!(
                "{MINIMAL}wasm = \"p.wasm\"\nhooks = [\"a\"]\n[[actions]]\nhook = \"b\"\ntitle = \"B\"\n"
            ),
            "doesn't list",
        ),
        (
            format!("{MINIMAL}[[migrations]]\nstep = 1\npart = \"ssh\"\n"),
            "need the hook",
        ),
        (
            format!(
                "{MINIMAL}[[migrations]]\nstep = 2\npart = \"a\"\n[[migrations]]\nstep = 2\npart = \"b\"\n"
            ),
            "rising step numbers",
        ),
        (
            format!("{MINIMAL}[[migrations]]\nstep = 0\npart = \"a\"\n"),
            "rising step numbers",
        ),
        (
            format!("{MINIMAL}[[migrations]]\nstep = 1\npart = \"\"\n"),
            "names no part",
        ),
        (
            format!("{MINIMAL}[[migrations]]\nstep = 1\npart = \"a\"\ntables = [\"x'\"]\n"),
            "the table",
        ),
        (
            format!(
                "{MINIMAL}wasm = \"p.wasm\"\nhooks = [\"a\"]\n[[actions]]\nhook = \"a\"\ntitle = \"\"\n"
            ),
            "no title",
        ),
    ] {
        let error = format!("{:#}", Manifest::parse(&text).unwrap_err());
        assert!(error.contains(expected), "{text}: {error}");
    }
}

#[test]
fn actions_and_texts_by_language() {
    let manifest = Manifest::parse(
        "id = \"demo\"\nname = { en = \"Demo\", zh-CN = \"演示\" }\nversion = \"1.0.0\"\n\
         api = \"0.1\"\nwasm = \"p.wasm\"\nhooks = [\"clean\"]\n\
         [[actions]]\nhook = \"clean\"\ntitle = { ja = \"掃除\" }\ndescription = \"Cleans.\"\n",
    )
    .unwrap();
    let languages = |tags: &[&str]| tags.iter().map(|tag| (*tag).to_owned()).collect::<Vec<_>>();
    assert_eq!(manifest.name.get(&languages(&["zh-CN", "en"])), "演示");
    // A language the text lacks falls back to English, and without English to any.
    assert_eq!(manifest.name.get(&languages(&["ru"])), "Demo");
    let action = &manifest.actions[0];
    assert_eq!(action.hook, "clean");
    assert_eq!(action.title.get(&languages(&["ru"])), "掃除");
    assert_eq!(action.description.get(&languages(&["ru"])), "Cleans.");
    assert!(manifest.description.is_empty());

    let manifest = Manifest::parse(&format!(
        "{MINIMAL}[[settings]]\nkey = \"ask_first\"\ndefault = true\ntitle = \"Ask first\"\n"
    ))
    .unwrap();
    assert_eq!(manifest.settings[0].key, "ask_first");
    assert!(manifest.settings[0].default && manifest.settings[0].description.is_empty());
}

#[test]
fn discover_reads_the_plugins_of_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("b", MINIMAL.to_owned()),
        ("a", "not toml at all [".to_owned()),
    ] {
        std::fs::create_dir(dir.path().join(name)).unwrap();
        std::fs::write(dir.path().join(name).join(MANIFEST_FILE_NAME), text).unwrap();
    }
    std::fs::create_dir(dir.path().join("no-manifest")).unwrap();

    let (plugins, rejected) = discover(dir.path(), Origin::User);
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].dir, dir.path().join("b"));
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].dir, dir.path().join("a"));

    assert_eq!(
        discover(&dir.path().join("missing"), Origin::User),
        (vec![], vec![])
    );
}
