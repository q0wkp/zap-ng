// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Steps with a plugin that runs: the test plugin of `crates/zap_ng_plugin` as one the user
//! installed, started and stopped in the plugin settings.

use std::path::Path;
use std::time::Duration;

use warpui::SingletonEntity as _;
use warpui::integration::{AssertionOutcome, TestStep};

use crate::plugins::PluginRuns;
pub use crate::plugins::RunState;
use crate::settings_view::plugins_page::{
    BACK_BUTTON_POSITION_ID, MEMORY_LIMIT_FIELD_POSITION_ID, MEMORY_LIMIT_SWITCH_POSITION_ID,
    page_button_position_id, start_button_position_id, stop_button_position_id,
};
use crate::view_components::toast_link_position_id;

const PLUGIN: &str = "probe";
/// Sleeps longer than a plugin may without counting as not responding, writes a line to the log,
/// and sleeps again.
const HOOK: &str = "sleep-log-sleep";
/// Takes 300 MB of memory.
const MEMORY_HOOK: &str = "take-memory";

const MANIFEST: &str = r#"
id = "probe"
version = "1.0"
api = "0.1"
wasm = "probe.wasm"
hooks = ["sleep-log-sleep", "take-memory"]

[name]
en = "Theme Collector"
zh-CN = "主题收集器"

[description]
en = "Collects themes from the directories you name."
zh-CN = "从你指定的目录收集主题。"

[[actions]]
hook = "sleep-log-sleep"

[actions.title]
en = "Collect…"
zh-CN = "收集…"

[actions.description]
en = "Looks through the directories again."
zh-CN = "重新查找这些目录。"

[[actions]]
hook = "take-memory"

[actions.title]
en = "Preview…"
zh-CN = "预览…"

[actions.description]
en = "Shows every theme it found."
zh-CN = "显示找到的全部主题。"
"#;

/// Builds the test plugin and puts it where the user's plugins are. Called in the test's set-up,
/// before the app starts.
pub fn install_probe_plugin() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/zap_ng_plugin/tests/fixtures/probe");
    let target = std::env::current_exe()
        .expect("the test knows its own executable")
        .with_file_name("probe-plugin");
    let status = command::blocking::Command::new("cargo")
        .args(["build", "--release", "--target", "wasm32-wasip2"])
        .arg("--target-dir")
        .arg(&target)
        .current_dir(source)
        .env_remove("CARGO_TARGET_DIR")
        // The user's toolchain, which cargo looks for there.
        .env(
            "HOME",
            std::env::var_os("ORIGINAL_HOME").expect("the test's set-up has it"),
        )
        .stdin(std::process::Stdio::null())
        .status()
        .expect("cargo should run");
    assert!(status.success(), "the test plugin was not built");

    let directory = crate::plugins::user_plugins_dir()
        .expect("the user's plugins have a directory")
        .join(PLUGIN);
    std::fs::create_dir_all(&directory).expect("the plugin's directory can be created");
    std::fs::write(directory.join("plugin.toml"), MANIFEST).expect("the manifest can be written");
    std::fs::copy(
        target.join("wasm32-wasip2/release/probe.wasm"),
        directory.join("probe.wasm"),
    )
    .expect("the component can be copied");
}

/// Clicks the plugin's button in the plugin settings.
pub fn start_probe_plugin() -> TestStep {
    TestStep::new("Start the plugin")
        .with_click_on_saved_position(start_button_position_id(PLUGIN, HOOK))
}

/// Clicks Stop beside it.
pub fn stop_probe_plugin() -> TestStep {
    TestStep::new("Stop the plugin")
        .with_click_on_saved_position(stop_button_position_id(PLUGIN, HOOK))
}

/// Clicks Stop on the notice that the plugin does not respond.
pub fn stop_probe_plugin_on_toast() -> TestStep {
    TestStep::new("Stop the plugin on the toast")
        .with_click_on_saved_position(toast_link_position_id(&crate::t!("common-stop")))
}

/// Waits until the plugin's call is in `state`; `None` is no call.
pub fn wait_for_probe_plugin(state: Option<RunState>, limit: Duration) -> TestStep {
    TestStep::new(&format!("Wait for the plugin: {state:?}"))
        .set_timeout(limit)
        .add_named_assertion(format!("the plugin's state is {state:?}"), move |app, _| {
            let found = app.read(|ctx| {
                PluginRuns::as_ref(ctx)
                    .of_plugin(PLUGIN)
                    .map(|run| run.state)
                    .next()
            });
            if found == state {
                AssertionOutcome::Success
            } else {
                AssertionOutcome::failure(format!("it is {found:?}"))
            }
        })
}

/// Clicks the button that has the plugin take memory.
pub fn start_probe_plugin_that_takes_memory() -> TestStep {
    TestStep::new("Have the plugin take memory")
        .with_click_on_saved_position(start_button_position_id(PLUGIN, MEMORY_HOOK))
}

/// Opens the plugin's own page.
pub fn open_probe_plugin_page() -> TestStep {
    TestStep::new("Open the plugin's page")
        .with_click_on_saved_position(page_button_position_id(PLUGIN))
}

/// Goes back from there to the list of plugins.
pub fn leave_plugin_page() -> TestStep {
    TestStep::new("Leave the plugin's page").with_click_on_saved_position(BACK_BUTTON_POSITION_ID)
}

/// Clicks the switch of the memory limit.
pub fn switch_memory_limit() -> TestStep {
    TestStep::new("Click the switch of the memory limit")
        .with_click_on_saved_position(MEMORY_LIMIT_SWITCH_POSITION_ID)
}

/// Clicks into the field of the memory limit, takes `erased` characters away and types `text`.
pub fn type_memory_limit(erased: usize, text: &str) -> TestStep {
    TestStep::new(&format!("Type the memory limit {text}"))
        .with_click_on_saved_position(MEMORY_LIMIT_FIELD_POSITION_ID)
        .with_keystrokes(&["end"])
        .with_keystrokes(&vec!["backspace"; erased])
        .with_typed_characters(&[text])
}

/// Clicks the link of the notice that the plugin went over its limit.
pub fn change_memory_limit_on_toast() -> TestStep {
    TestStep::new("Open the plugin's page from the toast").with_click_on_saved_position(
        toast_link_position_id(&crate::t!("plugins-change-memory-limit")),
    )
}

/// Waits until `zap-ng.toml` holds this memory limit for the plugin; `None` is none.
pub fn wait_for_memory_limit(limit: Option<&'static str>) -> TestStep {
    TestStep::new(&format!("Wait for the memory limit: {limit:?}")).add_named_assertion(
        format!("the memory limit is {limit:?}"),
        move |_, _| {
            let path = crate::settings::zap_ng_file::zap_ng_settings_file_path();
            let settings: toml::Table = std::fs::read_to_string(path)
                .unwrap_or_default()
                .parse()
                .expect("the settings can be read");
            let found = settings
                .get("plugins")
                .and_then(|plugins| plugins.get(PLUGIN)?.get("memory_limit")?.as_str());
            if found == limit {
                AssertionOutcome::Success
            } else {
                AssertionOutcome::failure(format!("it is {found:?}"))
            }
        },
    )
}
