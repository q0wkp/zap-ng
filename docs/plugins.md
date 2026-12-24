# Plugins

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/plugins.md">中文</a>
</p>

ZapNG's plugins are WebAssembly components that run in a sandbox. To install one, put its directory into `~/.zap-ng/plugins`.

## Writing a plugin

A plugin is a directory holding a manifest, `plugin.toml`, and a WebAssembly component built against the interface in [`crates/zap_ng_plugin/wit/plugin.wit`](../crates/zap_ng_plugin/wit/plugin.wit). In Rust it is a `cdylib` crate that generates its bindings with `wit-bindgen`, built with:

```sh
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2
```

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

| Key | Meaning |
|-----|---------|
| `id` | Lowercase letters, digits and hyphens; unique among plugins |
| `name`, `description` | Shown in the plugin settings; `description` is optional |
| `version` | The plugin's version |
| `api` | The version of the plugin interface, `"0.1"` |
| `wasm` | The component, a path inside the plugin's directory |
| `hooks` | The hooks the plugin can be called for |
| `enabled_by_default` | `false` keeps the plugin off until its switch is turned on; `true` when left out |
| `provides`, `requires` | Names such as `runtime:python`: a plugin is loaded only when an enabled plugin provides each name it requires, and after that plugin |
| `[[actions]]` | A button in the plugin settings |
| `[[settings]]` | A switch in the plugin settings; `key` holds lowercase letters, digits and underscores |

- `name`, `description` and the `title` and `description` of an action or a setting are either one text or a table with one text per language, such as `name = { en = "Example", zh-CN = "示例" }`. ZapNG shows the one of its interface language, or else the English one.
- An action's button calls the component's `handle` with `hook`, one of the manifest's `hooks`, and an empty payload, and shows what it answers. A call still running after 10 minutes is stopped.
- A setting's state is `<setting>` in the plugin's configuration, which the plugin reads as TOML text with the host's `plugin-config`; `default` holds while nothing is set.
- Every call runs a new instance of the component. What a plugin keeps between calls goes into its working directory, `/work`, the only directory it sees.
- Other directories and the system keychain are given only to the plugins shipped with ZapNG: a plugin of yours whose manifest has `[capabilities]` is not loaded.
- The plugins shipped with ZapNG also convert configuration of earlier versions, through the hook `migrate` and the `[[migrations]]` of their manifest: [How configuration of earlier versions is converted](design/configuration-migrations.md).

<a id="the-plugin-settings"></a>

## Plugin settings

Settings > Plugins lists the plugins found, each with its switch, the switches of its settings and the buttons of its actions, and says why a plugin is not loaded. `zap-ng.toml` holds what the switches set, and a plugin's configuration:

```toml
[plugins.<id>]
enabled = false

[plugins.<id>.config]
<key> = "<value>"
```

Restore… on the same page restores the factory settings. ZapNG then removes everything it saved on the computer and restarts as a new install: settings, themes, history, sessions, the secrets it saved in the system keychain, and the plugins in `~/.zap-ng/plugins`. Its log files stay.

## Building the shipped plugins

`script/build_plugins <DEST>` builds the plugins in [`plugins/`](../plugins) and puts each, with its manifest, into `<DEST>/<id>`.
