// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Runs the plugin in `plugins/import-zap`, as built for wasm32-wasip2, through the host. Where
//! that target isn't installed the test says so and passes.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use zap_ng_plugin::{HostDirs, HostServices, PluginHost};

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
        host.call(plugin, hook, payload, "", Duration::from_secs(60))
            .map_err(|error| format!("{error:#}"))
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
