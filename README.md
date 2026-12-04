<p align="center">
  <img src="./assets/zap-ng-logo.svg" alt="ZapNG logo" width="96">
</p>

# ZapNG

<p align="right">
    <strong>English</strong> | <a href="./README/README_CN.md">中文</a>
</p>

[![License](https://img.shields.io/badge/License-AGPL%20v3%20AND%20Apache%202.0%20AND%20OFL--1.1%20AND%20Bitstream--Vera-blue.svg)](#license)
[![Release](https://img.shields.io/github/v/release/q0wkp/zap-ng)](https://github.com/q0wkp/zap-ng/releases/latest)

ZapNG is a local-first agentic terminal for Linux and macOS, forked from [Warp](https://github.com/warpdotdev/warp).

## Table of Contents

- [Overview](#overview)
- [Features](#features)
- [Configuration](#configuration)
- [SSH extension](#ssh-extension)
- [Plugins](#plugins)
- [Logs](#logs)
- [Importing from Zap](#importing-from-zap)
- [Compatibility](#compatibility)
- [Changes from the Original Zap](#changes-from-the-original-zap)
- [Disclaimer](#disclaimer)
- [License](#license)
- [Author](#author)

## Overview

ZapNG began as my own build of [zerx-lab/zap](https://github.com/zerx-lab/zap), the original Zap, a fork of Warp that works without Warp's cloud services. Its author archived that repository on 2026-11-17, and since then this project is developed independently; it was named Zap until 2026-11-19.

ZapNG aims to be a superset of Warp, apart from the Warp features Zap removed on purpose: what it adds is kept apart from what Warp has, in settings and in code, so that Warp's fixes can still be taken.

## Features

- **Your own model providers**: agents talk to the providers you configure, with a built-in catalog of models, support for Ollama, an inspector for the requests sent, prompt overrides per profile, and redaction of secrets in what is sent.
- **Other vendors' CLI agents**: CLI agents run in the terminal with ZapNG's agent interface, also inside zmx sessions.
- **SSH manager**: saved hosts with their credentials in the system keychain, a file browser over SFTP, and the zmx sessions of a host to attach to.
- **Image previews**: clicking a path to an image shows a thumbnail in the link's tooltip, also for a path on an SSH host.
- **SSH extension**: ZapNG installs its own extension, zapify, on a host you connect to, and can instead use Warp's official extension where the host has it. See [SSH extension](#ssh-extension).
- **Plugins**: WebAssembly components that run in a sandbox. See [Plugins](#plugins).
- **Import from Zap**: see [Importing from Zap](#importing-from-zap).
- **Interface languages**: English, Chinese, Japanese and Russian.
- **Fixes from Warp**: fixes Warp made after ZapNG forked from it are ported; [CHANGES.csv](CHANGES.csv) lists them.

<!-- ## Installation: to be written once the packages carry the new name. -->

## Configuration

ZapNG keeps its settings in two files in the same directory, `~/.config/zap-ng` on Linux and `~/.zap-ng` on macOS:

| File | Holds |
|------|-------|
| `settings.toml` | The settings Warp has, under the paths Warp gives them, so that the file stays interchangeable with Warp's |
| `zap-ng.toml` | The settings only ZapNG has (model providers, BYOP, CLI agents, the interface language and fonts, the proxy, the SSH manager, sync, updates), and what concerns plugins and the log files' size |

Both files are watched: a change takes effect without a restart.

## SSH extension

In an SSH session, a program on the host gives ZapNG what the shell alone can't: the files, the repository state, running commands for the agent. ZapNG's own is called zapify. It is downloaded from ZapNG's release, checked against the release's signed SHA-256, and kept in `~/.zap-ng/remote-server` on the host.

ZapNG also speaks to Warp's official extension, which Warp installs in `~/.warp/remote-server`, for everything the two protocols share. With it, what ZapNG added is not available: the server file browser, chunked file transfer and remote image previews. ZapNG never changes Warp's install.

When a host has no zapify, ZapNG asks what to do: install zapify, use Warp's extension (offered where the host has it), or continue without an extension. With Remember for this host ticked, the answer is kept for that host, which is then not asked about again; Settings > Warpify lists these hosts, and removing one has it asked about again. Settings > Features has a switch that uses Warp's extension without asking wherever a host has it and no zapify. Where zapify can't be installed and the host has Warp's extension, ZapNG falls back to that. A chip of the prompt, with Warp's logo, says when Warp's extension serves the session; a switch in Settings > Features adds such a chip, with ZapNG's logo, for sessions zapify serves.

The original Zap's extension, which it installs in `~/.zap/remote-server`, is not compatible with zapify, and the two can't be installed on a host side by side. When a host that has no zapify still has the original Zap's extension, ZapNG says so and asks whether to uninstall it and install zapify: it then stops that extension, deletes `~/.zap/remote-server` and installs zapify. This is asked every time, also where zapify would otherwise be installed without asking; the other answers, using Warp's extension or continuing without one, leave the original Zap's extension as it is. If it can't be removed, zapify is not installed and the session goes on without an extension.

## Plugins

A plugin is a directory holding a manifest, `plugin.toml`, and a WebAssembly component built against the interface in [`crates/zap_ng_plugin/wit/plugin.wit`](crates/zap_ng_plugin/wit/plugin.wit). ZapNG loads the plugins shipped with it and the ones in `~/.zap-ng/plugins`, and calls each for the hooks its manifest names.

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

Settings > Plugins lists the plugins found, each with a switch that turns it on or off, the switches of its settings and the buttons of its actions, and says why a plugin is not loaded. `zap-ng.toml` holds what the switch sets, and a plugin's configuration:

```toml
[plugins.<id>]
enabled = false

[plugins.<id>.config]
<key> = "<value>"
```

The same page restores the factory settings: after a confirmation, ZapNG removes everything it saved on the computer (settings, themes, history, sessions, the secrets it saved in the system keychain, and the plugins in `~/.zap-ng/plugins`), keeps its log files, and restarts as a new install.

The plugins in [`plugins/`](plugins) are built with `script/build_plugins <DEST>`, which needs the Rust target `wasm32-wasip2`.

## Logs

The log file is rotated once it reaches 50 MB, also while ZapNG keeps running, and the oldest log files are deleted so that all of them together take at most 500 MB. `zap-ng.toml` changes both limits, in megabytes; a change takes effect at the next start, and `0` turns a limit off:

```toml
[logging]
max_file_size_mb = 50
max_total_size_mb = 500
```

## Importing from Zap

When it starts, ZapNG looks for a Zap install and, when it finds one, asks whether to import it: you can import, be asked again on the next start, or turn the question off. The Import button of the plugin Import from Zap, in Settings > Plugins, asks the same at any time. After an import, ZapNG asks at startup whether to import Zap's settings again once Zap's `settings.toml` was modified after the import: accepting replaces ZapNG's `settings.toml` with Zap's and copies nothing else. That question can be skipped for the change at hand. The plugin has a switch for each of the two questions in Settings > Plugins, and ticking Don't show again in a question turns its switch off. The import copies Zap's settings, files, history and data to ZapNG's directories, moves the settings that belong in `zap-ng.toml` there, gives the values Zap wrote under names of its own the names ZapNG reads, sets the tab the left panel showed to the name ZapNG reads, and copies the secrets saved in the system keychain, those of the SSH manager's servers included. Where Zap had its sync set up, the question also asks what becomes of the gist Zap synced to, since ZapNG names its gist otherwise and does not find it as it is: a copy is made for ZapNG, or the gist is renamed to be ZapNG's (Zap then no longer finds it), or the sync is not imported. Zap's own files are not changed or removed: once the import is done, ZapNG shows the shell command that removes Zap's directories, for you to run yourself.

The import replaces what ZapNG already has, so it is meant for a ZapNG that has not been used yet. Once the question is accepted, ZapNG restarts and imports before it opens its files. On macOS, the settings Zap kept in the system preferences are not imported.

## Compatibility

Releases are built for:

- Linux: x86_64
- macOS: aarch64 and x86_64

Windows is intentionally not supported, since I don't use ZapNG on Windows. If you want Windows support back, you
are welcome to do it in a fork of your own: [WINDOWS_REMOVAL.csv](WINDOWS_REMOVAL.csv) lists the commits and pull
requests that removed the Windows code and, for each file, where the commit changed it, which you may find helpful.
The places are the hunks of the commit's diff (`-<line>,<count> +<line>,<count>`, as `git show <commit> -- <file>`
prints them); the Note column says when they refer to another commit.

## Changes from the Original Zap

[CHANGES.csv](CHANGES.csv) lists what this project changed since [zerx-lab/zap](https://github.com/zerx-lab/zap) as
it was archived, one feature per row, with the commits and pull requests that carry it. Changes taken from other
projects (Warp's fixes, most of them as [grizmin/zap](https://github.com/grizmin/zap) adapted them to Zap) name their
authors, where they come from and their license, with thanks.

## Disclaimer

This project is not affiliated with, endorsed by, or sponsored by Denver Technologies, Inc. "Warp" is a trademark of Denver Technologies, Inc. and is referenced here solely for descriptive purposes.

This project is not affiliated with, endorsed by, or sponsored by Zap or its maintainers. "Zap" refers to the software developed by zerx-lab (https://github.com/zerx-lab/zap) and is referenced here solely for descriptive purposes.

The ZapNG logo is a modified version of the Zap logo, which the authors of Zap (https://github.com/zerx-lab/zap) distributed under the GNU Affero General Public License, version 3 (AGPL-3.0-only); its colours were changed and it was set on a dark tile.

## License

Copyright 2026 Tianyu (Sky) Lu

Except for the third-party code listed below, this repository is 
licensed under the GNU Affero General Public License, Version 3 (the 
"License"); you can redistribute and/or modify these files under the 
terms of version 3 of the License. You may obtain a copy of the License at

```plaintext
https://www.gnu.org/licenses/agpl-3.0.html
```

This program is distributed in the hope that it will be useful, but
WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the License
for more details.

### Third-Party Code

This repository includes the following third-party code, which remains under its respective original licenses:

| Code | Included As | License | Copyright | Modified |
|------|-------------|---------|-----------|----------|
| [Warp](https://github.com/warpdotdev/warp) | Forked from<br>Cherry-picked commits | [AGPL-3.0-only](LICENSES/Warp-AGPL-3.0-only.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [Warp](https://github.com/warpdotdev/warp) UI framework | Forked from, in `crates/zap_ng_ui` and `crates/zap_ng_ui_core` | [MIT](LICENSES/Warp-MIT.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [Zap](https://github.com/zerx-lab/zap) | Forked from | [AGPL-3.0-only](LICENSES/Warp-AGPL-3.0-only.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [grizmin/zap](https://github.com/grizmin/zap) | Cherry-picked commits | [AGPL-3.0-only](LICENSES/Warp-AGPL-3.0-only.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [Alacritty](https://github.com/alacritty/alacritty) | Copied into the terminal code, in `app/src/terminal` and `crates/warp_terminal/src/model` | [Apache-2.0](LICENSES/Alacritty-Apache-2.0.txt) | Copyright 2020 The Alacritty Project | Yes |
| [bash-preexec](https://github.com/rcaloras/bash-preexec) | Copied into `app/assets/bundled/bootstrap` | [MIT](app/assets/bundled/bootstrap/bash-preexec-LICENSE.md) | Copyright (c) 2017 Ryan Caloras and contributors (see https://github.com/rcaloras/bash-preexec) | Yes |
| [GitHub Desktop](https://github.com/desktop/desktop) | Copied into `app/src/code_review/diff_state.rs` | [MIT](app/src/code_review/GITHUB-DESKTOP-LICENSE) | Copyright (c) GitHub, Inc. | Yes |
| [Reachability](https://github.com/tonymillion/Reachability) | Copied into `crates/warpui/src/platform/mac/objc` | [BSD-2-Clause](LICENSES/Reachability-BSD-2-Clause.txt) | Copyright (c) 2011, Tony Million. | Yes |
| [tree-sitter-ruby](https://github.com/tree-sitter/tree-sitter-ruby) | Copied into `crates/languages/grammars/ruby/locals.scm` | [MIT](LICENSES/tree-sitter-ruby-MIT.txt) | Copyright (c) 2016 Rob Rix | No |
| [Windows Terminal](https://github.com/microsoft/terminal) | Copied into `crates/warpui/src/rendering/wgpu/shaders/glyph_shader.wgsl` | [MIT](LICENSES/WindowsTerminal-MIT.txt) | Copyright (c) Microsoft Corporation. | Yes |
| [Claude API skill](https://github.com/anthropics/skills) | Vendored in `resources/bundled/skills/claude-api` | [Apache-2.0](resources/bundled/skills/claude-api/LICENSE.txt) | Copyright 2026 Anthropic, PBC. | No |
| [Hack](https://github.com/source-foundry/Hack) | Vendored in `app/assets/bundled/fonts/hack` | [MIT AND Bitstream-Vera](app/assets/bundled/fonts/hack/LICENSE.md) | Copyright (c) 2018 Source Foundry Authors<br>Copyright (c) 2003 Bitstream Inc. | No |
| [models.dev](https://github.com/anomalyco/models.dev) | Vendored in `app/resources/models_dev` | [MIT](app/resources/models_dev/LICENSE) | Copyright (c) 2025 models.dev | No |
| [Roboto](https://github.com/googlefonts/roboto-3-classic) | Vendored in `app/assets/bundled/fonts/roboto` | [OFL-1.1](app/assets/bundled/fonts/roboto/LICENSE.txt) | Copyright 2011 The Roboto Project Authors (https://github.com/googlefonts/roboto-classic) | No |
| [rust-genai](https://github.com/jeremychone/rust-genai) | Vendored in `lib/rust-genai` | [MIT OR Apache-2.0](lib/rust-genai/LICENSE-MIT) | Copyright (c) 2025 Jeremy Chone | Yes |
| [skill-creator skill](https://github.com/anthropics/skills) | Vendored in `resources/bundled/skills/create-skill` | [Apache-2.0](resources/bundled/skills/create-skill/LICENSE.txt) | Copyright 2026 Anthropic, PBC. | No |

All other code in this repository, including changes made to the code 
above, is licensed under the GNU Affero General Public License, Version 3. The commit history of 
this repository, together with snippets and file headers marked in the 
source files, identifies which code belongs to which project. Files that 
contain code from more than one project are subject to all applicable 
licenses. Contributions to this repository are accepted only under the 
GNU Affero General Public License, Version 3 ("inbound = outbound" principle).

## Author

Tianyu (Sky) Lu
