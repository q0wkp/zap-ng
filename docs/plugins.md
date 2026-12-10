# Plugins

<p align="right">
    <strong>English</strong> | <a href="./plugins.zh-CN.md">中文</a>
</p>

ZapNG's plugins are WebAssembly components that run in a sandbox.

## Writing a plugin

A plugin is a directory holding a manifest, `plugin.toml`, and a WebAssembly component built against the interface in [`crates/zap_ng_plugin/wit/plugin.wit`](../crates/zap_ng_plugin/wit/plugin.wit). ZapNG loads the plugins shipped with it and the ones in `~/.zap-ng/plugins`, and calls each for the hooks its manifest names.

```toml
id = "example"
name = "Example"
version = "0.1.0"
api = "0.1"
wasm = "example.wasm"
hooks = ["<hook>"]

[[actions]]
hook = "<hook>"
title = "<Button text>"
description = "<What the button does>"

[[settings]]
key = "<setting>"
default = true
title = "<Switch label>"
description = "<What the switch turns on>"
```

- `name`, `description` and the `title` and `description` of an action or a setting are either one text or a table with one text per language, such as `name = { en = "Example", zh-CN = "示例" }`; ZapNG shows the one of its interface language, or else the English one.
- A setting is a switch in the plugin settings. Its state is `<setting>` in the plugin's configuration, which the plugin reads with the host's `plugin-config`; `default` holds while nothing is set.
- An action is a button in the plugin settings: it calls the plugin for `hook`, one of its `hooks`, with an empty payload, and shows what the plugin answers.

- A plugin runs in a sandbox: it sees a working directory of its own and the functions of the host interface.
- Directories outside its working directory, and the system keychain, are given only to the plugins shipped with ZapNG.
- A plugin can provide a name that others require (`provides = ["runtime:<name>"]`, `requires = ["runtime:<name>"]`), such as a language runtime, and is loaded before them.

<a id="the-plugin-settings"></a>

## Plugin settings

Settings > Plugins lists the plugins found, each with a switch that turns it on or off, the switches of its settings and the buttons of its actions, and says why a plugin is not loaded. `zap-ng.toml` holds what the switch sets, and a plugin's configuration:

```toml
[plugins.<id>]
enabled = false

[plugins.<id>.config]
<key> = "<value>"
```

The same page restores the factory settings: after a confirmation, ZapNG removes everything it saved on the computer (settings, themes, history, sessions, the secrets it saved in the system keychain, and the plugins in `~/.zap-ng/plugins`), keeps its log files, and restarts as a new install.

## Building the shipped plugins

The plugins in [`plugins/`](../plugins) are built with `script/build_plugins <DEST>`, which needs the Rust target `wasm32-wasip2`.
