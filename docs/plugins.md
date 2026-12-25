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
| `[steps]` | The text of each step the plugin reports with `progress`, by the step's name: `<step> = "<Text>"` |

- `name`, `description`, the text of a step, and the `title` and `description` of an action or a setting are either one text or a table with one text per language, such as `name = { en = "Example", zh-CN = "示例" }`. ZapNG shows the one of its interface language, or else the English one.
- An action's button calls the component's `handle` with `hook`, one of the manifest's `hooks`, and an empty payload, and shows what it answers. The call may take [as long as it needs](#a-plugin-that-runs-long).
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
memory_limit = "512 MB"

[plugins.<id>.config]
<key> = "<value>"
```

Restore… on the same page restores the factory settings. ZapNG then removes everything it saved on the computer and restarts as a new install: settings, themes, history, sessions, the secrets it saved in the system keychain, the plugins in `~/.zap-ng/plugins`, and the downloaded add-on components. Its log files stay.

<a id="a-plugin-that-runs-long"></a>

### A plugin that runs long

A plugin has no time limit. While it works, Settings > Plugins shows it as Running with a Stop button, which stops it at once.

After 30 seconds without a sign of life, a log line or any other call into ZapNG, it is shown as Not responding, and a notice offers to stop it or to ignore that. That does not mean it has hung: it may still be computing, and is shown as running again at its next sign of life. Ignore, which closing the notice does too, lets it go on without another notice until the next time you start it; Settings > Plugins still shows it as Not responding, with its Stop button. A question of the system keychain does not count against it.

An import and the conversion of configuration from an earlier version run before the main window opens. When one takes longer than a second, a small window in your theme shows how far it is, with the same Stop button. Only if that window can't be shown does ZapNG stop a plugin by itself, once it does not respond, so that the main window opens.

A plugin that ZapNG stopped that way, or that crashed, is reported in a dialog of the main window. Its text says what the plugin was doing, for whoever looks into it. You can select and copy it, or save it with Save to file…; ZapNG sends it nowhere and leaves secrets and the path of your home directory out. The same text is in the log.

<a id="a-plugins-memory-limit"></a>

### A plugin's memory limit

A plugin may use as much memory as it asks for, up to the 4 GB the sandbox gives any plugin. To hold one down, open its own page with Settings… in its row, turn on Memory limit and give an amount in MB or GB. The limit applies from the plugin's next run, and to the built-in plugins as well.

A plugin that goes over its limit is stopped, and a notice says so. Configuration files it was replacing are then whole, as after Stop. The limit stays while the plugin is turned off, and ZapNG removes it at the first start after you removed the plugin.

## Building the shipped plugins

`script/build_plugins <DEST>` builds the plugins in [`plugins/`](../plugins) and puts each, with its manifest, into `<DEST>/<id>`.
