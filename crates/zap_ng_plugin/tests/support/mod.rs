// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The plugin in `plugins/import-zap`, built for the tests that run it.

use std::path::Path;

use zap_ng_plugin::{ConfigPaths, Origin, Plugin, discover};

/// The configuration files under `home`, as on Linux.
pub fn config_files(home: &Path) -> ConfigPaths {
    ConfigPaths {
        settings: home.join(".config/zap-ng/settings.toml"),
        zap_ng: home.join(".config/zap-ng/zap-ng.toml"),
        ssh_profiles: home.join(".config/zap-ng/ssh-profiles.toml"),
        ssh_manager: home.join(".config/zap-ng/ssh/manager.toml"),
        imported_settings: home.join(".config/zap/settings.toml"),
    }
}

/// Builds the plugin for wasm32-wasip2 and puts it under `home` as an install has it. `None`,
/// with a note, where that target isn't installed.
#[allow(clippy::disallowed_methods, clippy::disallowed_types)]
pub fn upgrade_assistant(home: &Path) -> Option<Plugin> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/import-zap");
    let target_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("import-zap");
    let output = std::process::Command::new(env!("CARGO"))
        .args([
            "build",
            "--release",
            "--target",
            "wasm32-wasip2",
            "--target-dir",
        ])
        .arg(&target_dir)
        .current_dir(&source)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .stdin(std::process::Stdio::null())
        .output()
        .expect("cargo should run");
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("wasm32-wasip2") && stderr.contains("not installed") {
            eprintln!("skipped: the target wasm32-wasip2 is not installed");
            return None;
        }
        panic!("building the plugin failed:\n{stderr}");
    }

    let plugin_dir = home.join("bundled/import-zap");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::copy(source.join("plugin.toml"), plugin_dir.join("plugin.toml")).unwrap();
    std::fs::copy(
        target_dir.join("wasm32-wasip2/release/import_zap.wasm"),
        plugin_dir.join("import_zap.wasm"),
    )
    .unwrap();
    let (mut plugins, rejected) = discover(&home.join("bundled"), Origin::Bundled);
    assert_eq!(rejected, []);
    plugins.pop()
}
