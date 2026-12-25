// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use toml_edit::DocumentMut;

use super::*;
use crate::test_support::{unheard, PlainFiles};

fn routes() -> Vec<(String, String)> {
    [
        ("agents.warp_agent.providers", "providers"),
        ("network.proxy_url", "network.proxy.url"),
        ("network.proxy_mode", "network.proxy.mode"),
        ("appearance.language", "appearance.language"),
        (
            "updates.automatic_updates_enabled",
            "updates.automatic_updates_enabled",
        ),
    ]
    .map(|(from, to)| (from.to_owned(), to.to_owned()))
    .to_vec()
}

const ZAP_SETTINGS: &str = r#"# my settings
[appearance]
language = "zh-CN"

[appearance.themes]
theme = "Dracula" # keep

[network]
proxy_url = "http://proxy:8080"
proxy_mode = "manual"

[agents.warp_agent]
is_any_ai_enabled = true

[[agents.warp_agent.providers]]
id = "p1"
name = "Local"

[[agents.warp_agent.providers]]
id = "p2"
name = "Other"
"#;

#[test]
fn routed_settings_move_and_the_rest_stays() {
    let (settings, zap_ng, moved) = split_settings(ZAP_SETTINGS, "", &routes()).unwrap();
    assert_eq!(moved, 4);

    let settings: DocumentMut = settings.parse().unwrap();
    assert_eq!(
        settings["appearance"]["themes"]["theme"].as_str(),
        Some("Dracula")
    );
    assert_eq!(
        settings["agents"]["warp_agent"]["is_any_ai_enabled"].as_bool(),
        Some(true)
    );
    assert!(settings["appearance"].get("language").is_none());
    assert!(settings["agents"]["warp_agent"].get("providers").is_none());
    // The table the move emptied is gone, comments on what stayed are kept.
    assert!(settings.get("network").is_none());
    assert!(settings.to_string().contains("# my settings"));
    assert!(settings.to_string().contains("# keep"));

    let zap_ng: DocumentMut = zap_ng.parse().unwrap();
    assert_eq!(zap_ng["appearance"]["language"].as_str(), Some("zh-CN"));
    assert_eq!(
        zap_ng["network"]["proxy"]["url"].as_str(),
        Some("http://proxy:8080")
    );
    assert_eq!(zap_ng["network"]["proxy"]["mode"].as_str(), Some("manual"));
    let providers = zap_ng["providers"].as_array_of_tables().unwrap();
    assert_eq!(providers.len(), 2);
    assert_eq!(providers.get(1).unwrap()["name"].as_str(), Some("Other"));
}

#[test]
fn what_zap_ng_toml_already_holds_is_kept() {
    let existing =
        "[plugins.import-zap]\nenabled = true\n\n[network.proxy]\nno_proxy = \"localhost\"\n";
    let (_, zap_ng, moved) = split_settings(ZAP_SETTINGS, existing, &routes()).unwrap();
    assert_eq!(moved, 4);
    let zap_ng: DocumentMut = zap_ng.parse().unwrap();
    assert_eq!(
        zap_ng["plugins"]["import-zap"]["enabled"].as_bool(),
        Some(true)
    );
    assert_eq!(
        zap_ng["network"]["proxy"]["no_proxy"].as_str(),
        Some("localhost")
    );
    assert_eq!(
        zap_ng["network"]["proxy"]["url"].as_str(),
        Some("http://proxy:8080")
    );
}

#[test]
fn settings_without_routed_ones_are_left_alone() {
    let text = "[appearance.themes]\ntheme = \"Dark\"\n";
    assert_eq!(
        split_settings(text, "", &routes()).unwrap(),
        (text.to_owned(), String::new(), 0)
    );
    assert!(split_settings("not [toml", "", &routes()).is_err());
}

fn values() -> Vec<(String, String, String)> {
    vec![(
        "code.editor.open_file_editor".to_owned(),
        "zap".to_owned(),
        "warp".to_owned(),
    )]
}

#[test]
fn a_value_zap_named_after_itself_gets_the_name_zap_ng_reads() {
    let text = "[code.editor]\nopen_file_editor = \"zap\" # mine\nlayout = \"split_pane\"\n";
    let (renamed_text, renamed) = rename_values(text, &values()).unwrap();
    assert_eq!(renamed, 1);
    assert_eq!(
        renamed_text,
        "[code.editor]\nopen_file_editor = \"warp\" # mine\nlayout = \"split_pane\"\n"
    );

    // Another value, another kind of value and a missing setting are left as they are.
    for text in [
        "[code.editor]\nopen_file_editor = \"system_default\"\n",
        "[code.editor.open_file_editor]\nexternal_editor = \"zed\"\n",
        "[code]\nother = \"zap\"\n",
    ] {
        assert_eq!(
            rename_values(text, &values()).unwrap(),
            (text.to_owned(), 0)
        );
    }
    assert!(rename_values("not [toml", &values()).is_err());
}

#[test]
fn the_directories_of_a_zap_install_are_copied() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    assert_eq!(detect(home), [""; 0]);

    let write = |path: &str, text: &str| {
        let path = home.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(".zap/prompts/system.j2", "prompt");
    write(".zap/remote-server/zap-oss", "binary");
    write(".config/zap/settings.toml", ZAP_SETTINGS);
    write(".config/zap/user_preferences.json", "{}");
    write(".local/state/zap/warp.sqlite", "db");
    write(".local/state/zap/warp.sqlite-wal", "wal");
    write(".local/state/zap/zap.log", "log");
    write(".local/state/zap/logs/old.log", "log");
    // An import that was stopped left this; nothing of it is put in place.
    write(".zap-ng/.zap-ng-import/prompts/unfinished.j2", "half");
    write(".local/share/zap-ng/.zap-ng-import/other", "half");
    // What ZapNG created on its first start is replaced.
    write(".local/state/zap-ng/warp.sqlite", "fresh");
    write(
        ".config/zap-ng/zap-ng.toml",
        "[plugins.import-zap]\nenabled = true\n",
    );

    assert_eq!(detect(home), [".zap", ".config/zap", ".local/state/zap"]);
    let report = import_files(home, &PlainFiles(home), &routes(), &values(), &unheard());
    assert_eq!(report.errors, [""; 0]);
    assert_eq!((report.files, report.settings_moved), (5, 4));

    let read = |path: &str| std::fs::read_to_string(home.join(path)).unwrap();
    assert_eq!(read(".zap-ng/prompts/system.j2"), "prompt");
    assert_eq!(read(".local/state/zap-ng/warp.sqlite"), "db");
    assert_eq!(read(".local/state/zap-ng/warp.sqlite-wal"), "wal");
    assert_eq!(read(".config/zap-ng/user_preferences.json"), "{}");
    assert!(!home.join(".zap-ng/remote-server").exists());
    assert!(!home.join(".local/state/zap-ng/zap.log").exists());
    assert!(!home.join(".local/state/zap-ng/logs").exists());

    assert!(!read(".config/zap-ng/settings.toml").contains("proxy_url"));
    let zap_ng = read(".config/zap-ng/zap-ng.toml");
    assert!(
        zap_ng.contains("[plugins.import-zap]") && zap_ng.contains("http://proxy:8080"),
        "{zap_ng}"
    );
    // Zap's own files are as they were.
    assert_eq!(read(".config/zap/settings.toml"), ZAP_SETTINGS);
    assert!(!home.join(".zap-ng/prompts/unfinished.j2").exists());
    for directory in [
        ".zap-ng",
        ".config/zap-ng",
        ".local/share/zap-ng",
        ".local/state/zap-ng",
    ] {
        assert!(!home.join(directory).join(STAGING_DIRECTORY).exists());
    }
}

#[test]
fn a_link_in_the_place_of_a_file_stays_a_link() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir_all(home.join(".zap")).unwrap();
    std::fs::create_dir_all(home.join(".zap-ng")).unwrap();
    std::fs::write(home.join(".zap/mine.toml"), "zap's").unwrap();
    std::fs::write(home.join("linked.toml"), "zap-ng's").unwrap();
    std::os::unix::fs::symlink("../linked.toml", home.join(".zap-ng/mine.toml")).unwrap();

    let report = import_files(home, &PlainFiles(home), &routes(), &values(), &unheard());
    assert_eq!((report.files, report.errors), (1, Vec::new()));
    assert!(home.join(".zap-ng/mine.toml").is_symlink());
    let linked = std::fs::read_to_string(home.join("linked.toml")).unwrap();
    assert_eq!(linked, "zap's");
}

#[test]
fn importing_only_the_settings_leaves_the_other_files() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir_all(home.join(".config/zap/themes")).unwrap();
    std::fs::write(home.join(".config/zap/settings.toml"), ZAP_SETTINGS).unwrap();
    std::fs::write(home.join(".config/zap/themes/mine.yaml"), "zap's").unwrap();
    std::fs::create_dir_all(home.join(".config/zap-ng/themes")).unwrap();
    std::fs::write(home.join(".config/zap-ng/settings.toml"), "old = true\n").unwrap();
    std::fs::write(home.join(".config/zap-ng/themes/mine.yaml"), "zap-ng's").unwrap();
    std::fs::write(
        home.join(".config/zap-ng/zap-ng.toml"),
        "[plugins.import-zap.config]\nask_to_update = false\n",
    )
    .unwrap();

    let report = import_settings(&PlainFiles(home), &routes(), &values(), &unheard());
    assert_eq!(report.errors, Vec::<String>::new());
    assert_eq!(report.files, 1);
    assert!(report.settings_moved > 0);

    let settings = std::fs::read_to_string(home.join(".config/zap-ng/settings.toml")).unwrap();
    assert!(settings.contains("Dracula") && !settings.contains("old = true"));
    assert_eq!(
        std::fs::read_to_string(home.join(".config/zap-ng/themes/mine.yaml")).unwrap(),
        "zap-ng's"
    );
    // What zap-ng.toml held stays, beside the settings moved into it.
    let zap_ng = std::fs::read_to_string(home.join(".config/zap-ng/zap-ng.toml")).unwrap();
    assert!(zap_ng.contains("ask_to_update = false") && zap_ng.contains("proxy"));
}

/// What is said of the progress while Zap's directories in `home` are imported.
fn progress_of(home: &Path) -> Vec<(u64, u64, String)> {
    let said = std::cell::RefCell::new(Vec::new());
    let report = |done: u64, total: u64, step: &str| {
        said.borrow_mut().push((done, total, step.to_owned()));
    };
    let progress = Progress::new(&report);
    progress.plan(import_size(Some(home)));
    import_files(home, &PlainFiles(home), &routes(), &values(), &progress);
    said.take()
}

#[test]
fn the_progress_of_an_import_follows_the_bytes() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir_all(home.join(".local/state/zap/logs")).unwrap();
    std::fs::create_dir_all(home.join(".config/zap")).unwrap();
    std::fs::write(home.join(".config/zap/settings.toml"), ZAP_SETTINGS).unwrap();
    let write = |name: &str, megabytes: usize| {
        let path = home.join(".local/state/zap").join(name);
        std::fs::write(path, vec![1; megabytes << 20]).unwrap();
    };
    write("warp.sqlite", 20);
    write("logs/not copied", 50);

    let said = progress_of(home);
    let total = import_size(Some(home));
    assert_eq!(total, (21 << 20) + 2 * FILE_SIZE);
    assert_eq!(said[0], (0, total, FILES.to_owned()));
    assert_eq!(said[said.len() - 1], (total, total, SETTINGS.to_owned()));
    assert!(said.is_sorted_by_key(|(done, _, _)| *done));
    // The one large file is seen on its way.
    assert!(said.len() > 50, "{said:?}");
    // Until the settings are done there is still something to do.
    assert!(said[..said.len() - 1]
        .iter()
        .all(|(done, _, _)| *done < total));
}

#[test]
fn a_file_that_cannot_be_copied_holds_nothing_up() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    std::fs::create_dir_all(home.join(".zap")).unwrap();
    // A directory stands where the file is to go.
    std::fs::create_dir_all(home.join(".zap-ng/one/two")).unwrap();
    std::fs::write(home.join(".zap/one"), "zap's").unwrap();
    let total = import_size(Some(home));
    assert_eq!(
        progress_of(home).last(),
        Some(&(total, total, SETTINGS.to_owned()))
    );
}

#[test]
fn an_error_does_not_quote_the_settings() {
    let settings = "[network]\nproxy_url = \"http://me:hunter2@proxy\"\nproxy_url = hunter2\n";
    for error in [
        rename_values(settings, &values()).unwrap_err(),
        split_settings(settings, "", &routes()).unwrap_err(),
    ] {
        assert!(error.starts_with("settings.toml, line 3: "), "{error}");
        assert!(!error.contains("hunter2"), "{error}");
    }
    let error = split_settings(ZAP_SETTINGS, settings, &routes()).unwrap_err();
    assert!(error.starts_with("zap-ng.toml, line 3: "), "{error}");
    assert!(!error.contains("hunter2"), "{error}");
}
