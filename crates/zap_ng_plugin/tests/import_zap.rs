// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Runs the plugin in `plugins/import-zap`, as built for wasm32-wasip2, through the host. Where
//! that target isn't installed the test says so and passes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use zap_ng_plugin::{HostDirs, HostServices, PluginHost, Run, Stopped};

mod support;

#[derive(Default)]
struct Keychain {
    written: Mutex<Vec<(String, String)>>,
}

impl HostServices for Keychain {
    fn read_secret(&self, service: &str, key: &str) -> Result<Option<String>, String> {
        Ok((service == "dev.zap.Zap" && key == "AiApiKeys").then(|| "secret".to_owned()))
    }

    fn write_secret(&self, key: &str, value: &str) -> Result<(), String> {
        self.written
            .lock()
            .unwrap()
            .push((key.to_owned(), value.to_owned()));
        Ok(())
    }

    fn copy_ssh_secret(&self, _: &str, _: &str) -> Result<bool, String> {
        panic!("nothing here copies a secret of an SSH host")
    }

    fn copy_ssh_passphrase(&self, _: &str, _: &str, _: &str) -> Result<bool, String> {
        panic!("nothing here copies a passphrase")
    }

    fn delete_ssh_passphrases(&self, _: &[String]) -> Result<(), String> {
        panic!("nothing here deletes a passphrase")
    }
}

#[test]
fn a_zap_install_is_imported() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let Some(plugin) = support::upgrade_assistant(home) else {
        return;
    };
    let plugin = &plugin;

    let keychain = Arc::new(Keychain::default());
    let host = PluginHost::new(
        HostDirs {
            home: home.to_owned(),
            work: home.join("work"),
            placed: Default::default(),
            config_files: support::config_files(home),
        },
        keychain.clone(),
    )
    .unwrap();
    let call = |hook: &str, payload: &str| {
        let run = Run::default();
        let answer = host.call(plugin, hook, payload, "", &run);
        eprintln!("{hook} took {} bytes of memory", run.peak_memory());
        answer.map_err(|error| format!("{error:#}"))
    };

    assert_eq!(call("detect", "").unwrap(), "[]");

    std::fs::create_dir_all(home.join(".config/zap")).unwrap();
    std::fs::write(
        home.join(".config/zap/settings.toml"),
        "[network]\nproxy_url = \"http://proxy\"\n\n[appearance.themes]\ntheme = \"Dark\"\n\n[code.editor]\nopen_file_editor = \"zap\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(home.join(".local/state/zap")).unwrap();
    std::fs::write(home.join(".local/state/zap/warp.sqlite"), "db").unwrap();

    assert_eq!(
        call("detect", "").unwrap(),
        r#"[".config/zap",".local/state/zap"]"#
    );
    let report = call(
        "import",
        r#"{"settings_routes":[["network.proxy_url","network.proxy.url"]],"settings_values":[["code.editor.open_file_editor","zap","warp"]]}"#,
    )
    .unwrap();
    assert_eq!(
        report,
        r#"{"files":2,"settings_moved":1,"settings_renamed":1,"secrets":1,"errors":[]}"#
    );

    let read = |path: &str| std::fs::read_to_string(home.join(path)).unwrap();
    assert_eq!(read(".local/state/zap-ng/warp.sqlite"), "db");
    assert_eq!(
        read(".config/zap-ng/settings.toml"),
        "[appearance.themes]\ntheme = \"Dark\"\n\n[code.editor]\nopen_file_editor = \"warp\"\n"
    );
    assert_eq!(
        read(".config/zap-ng/zap-ng.toml"),
        "[network.proxy]\nurl = \"http://proxy\"\n"
    );
    assert_eq!(
        *keychain.written.lock().unwrap(),
        [("AiApiKeys".to_owned(), "secret".to_owned())]
    );
    // Zap's own files are as they were.
    assert!(read(".config/zap/settings.toml").contains("proxy_url"));
}

/// Every file under `root` with its text, but for what is in `work`.
fn files(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            let text = std::fs::read_to_string(&path).unwrap();
            found.insert(path, text);
        }
    }
    found
}

/// Whatever the plugin is doing when it is stopped, ZapNG has its own files or Zap's.
#[test]
fn an_import_stopped_anywhere_leaves_the_old_files_or_the_new_ones() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let Some(plugin) = support::upgrade_assistant(home) else {
        return;
    };
    let write = |path: &str, text: &str| {
        let path = home.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write(
        ".config/zap/settings.toml",
        "[network]\nproxy_url = \"http://proxy\"\n",
    );
    write(".config/zap/themes/one.yaml", "zap's");
    write(".config/zap/themes/two.yaml", "zap's");
    write(".local/state/zap/warp.sqlite", "zap's");
    let own_files = || {
        let _ = std::fs::remove_dir_all(home.join(".config/zap-ng"));
        let _ = std::fs::remove_dir_all(home.join(".local/state/zap-ng"));
        write(".config/zap-ng/settings.toml", "own = true\n");
        write(".config/zap-ng/themes/two.yaml", "own");
        write(".local/state/zap-ng/warp.sqlite", "own");
    };
    let host = PluginHost::new(
        HostDirs {
            home: home.to_owned(),
            work: home.join("work"),
            placed: Default::default(),
            config_files: support::config_files(home),
        },
        Arc::new(Keychain::default()),
    )
    .unwrap();
    let import = |run: &Run| {
        let payload = r#"{"settings_routes":[["network.proxy_url","network.proxy.url"]]}"#;
        host.call(&plugin, "import", payload, "", run)
    };
    let read = || {
        let staging = |path: &Path| {
            path.components()
                .any(|part| part.as_os_str() == ".zap-ng-import")
        };
        let mut found = files(&home.join(".config/zap-ng"));
        found.extend(files(&home.join(".local/state/zap-ng")));
        found.retain(|path, _| !staging(path));
        found
    };

    own_files();
    let old = read();
    import(&Run::default()).unwrap();
    let new = read();
    assert_ne!(old, new);

    // Whether an import stopped at its `sign`th sign of life changed the files; `None` when it
    // was done before.
    let changes = |sign| {
        own_files();
        let run = Run::default();
        run.stop_at_sign(sign);
        match import(&run) {
            Ok(_) => return None,
            Err(error) => assert!(error.is::<Stopped>(), "{error:#}"),
        }
        let found = read();
        if found != old {
            assert_eq!(found, new, "stopped at sign {sign}");
        }
        Some(found != old)
    };
    // Each import compiles the component, so a few are stopped on the way, and then those
    // around the point where the files change.
    let mut unchanged = 0;
    let mut changed = 25;
    while changes(changed) == Some(false) {
        unchanged = changed;
        changed += 25;
    }
    while unchanged + 1 < changed {
        let between = (unchanged + changed) / 2;
        match changes(between) {
            Some(false) => unchanged = between,
            Some(true) | None => changed = between,
        }
    }
    eprintln!("the files change at sign {changed}");
    assert!(unchanged > 0 && changes(changed) == Some(true));

    // The next start removes what the stopped import had copied.
    own_files();
    write(".config/zap-ng/.zap-ng-import/themes/one.yaml", "half");
    host.call(&plugin, "migrate", r#"{"steps":[]}"#, "", &Run::default())
        .unwrap();
    assert!(!home.join(".config/zap-ng/.zap-ng-import").exists());
}
