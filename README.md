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
- [SSH profiles](#ssh-profiles)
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
- **SSH profiles**: the hosts you connect to, kept as profiles in groups that pass their settings down, opened from a tree in the left panel or a selector, with a file browser over SFTP, port forwarding and jump hosts. See [SSH profiles](#ssh-profiles).
- **Guarded tab close buttons**: a tab's close button shows only while the pointer is on the tab, so a click meant for the tab can land on it. When the button is clicked less than 250 ms after the pointer reached it, ZapNG asks before closing the tab. The question can be turned off in Settings > Appearance > Tabs or from the dialog itself, and the time is `appearance.tabs.quick_close_threshold_ms` in `zap-ng.toml`.
- **Image previews**: clicking a path to an image shows a thumbnail in the link's tooltip, also for a path on an SSH host.
- **SSH extension**: ZapNG installs its own extension, zapify, on a host you connect to, and can instead use Warp's official extension where the host has it. See [SSH extension](#ssh-extension).
- **Plugins**: WebAssembly components that run in a sandbox. See [Plugins](#plugins).
- **Import from Zap**: see [Importing from Zap](#importing-from-zap).
- **Interface languages**: English, Chinese, Japanese and Russian.
- **Signed updates**: ZapNG updates itself from its GitHub releases, replacing the installed app or AppImage where it stands and starting the new version. A DMG or AppImage is installed only when its SHA-256 carries the release's OpenPGP signature, by the key ZapNG was built with; where ZapNG may not write its own folder on macOS, it opens the DMG for you to install instead. Installs from a package manager are updated by that package manager. The About page in the settings also installs an update you pick, a DMG or AppImage on your computer or at an http(s) address: it is checked the same way when its `.sha256` and `.sha256.asc` files lie next to it, and otherwise ZapNG warns you and installs it only if you confirm.
- **Fixes from Warp**: fixes Warp made after ZapNG forked from it are ported; [CHANGES.tsv](CHANGES.tsv) lists them.

<!-- ## Installation: to be written once the packages carry the new name. -->

## Configuration

ZapNG keeps its settings in two files in the same directory, `~/.config/zap-ng` on Linux and `~/.zap-ng` on macOS:

| File | Holds |
|------|-------|
| `settings.toml` | The settings Warp has, under the paths Warp gives them, so that the file stays interchangeable with Warp's |
| `zap-ng.toml` | The settings only ZapNG has (model providers, BYOP, CLI agents, the interface language and fonts, the proxy, SSH sessions, sync, updates), and what concerns plugins and the log files' size |

Both files are watched: a change takes effect without a restart.

## SSH profiles

A profile is a host to connect to with its settings. Profiles live in groups, and a setting a profile leaves unset is taken from its group, then from the defaults for all profiles, so that a user name, a key or a jump host is set once for many hosts. The hosts of `~/.ssh/config` are listed too, in the group Imported from .ssh/config, and connect as `ssh <alias>` does.

| To | Do |
|----|----|
| Browse the profiles | Open the tree in the left panel (`ctrl-5` on macOS, `alt-5` on Linux). A double click or Enter connects; the menu of a row edits, duplicates, moves, hides or deletes it, and opens its files over SFTP |
| Get back into a zmx session | In the tree, the arrow before a profile lists its host's zmx sessions under it, with each session's working directory and clients; This computer, at the top when zmx is installed here, lists the local ones. A click on a session opens a tab attached to it, New zmx session creates one by name, and the buttons of a session's row detach its clients or end it |
| Connect quickly | Open the selector (`cmd-e` on macOS, `alt-shift-e` on Linux), type a part of a name or host, and press Enter. An address typed there, `[<USER>@]<HOST>[:<PORT>]`, connects without a profile |
| Manage them all | Settings > SSH profiles lists every profile and group, creates one from scratch or from an existing one, and holds the defaults and the options of the manager |

A profile is edited in a dialog with these tabs:

| Tab | Holds |
|-----|-------|
| General | How the host is reached (directly, through a jump host, a proxy command, a SOCKS or an HTTP proxy), the host, port and user, how to authenticate (password, private keys, the agent, keyboard-interactive), a shared credential, the root password, the zmx session to attach to, notes |
| Ports | The ports forwarded when the session starts: local, remote and dynamic (SOCKS) |
| Advanced | Agent and X11 forwarding, hiding the host's greeting, reusing one connection for further tabs, the directory to start in, the terminal type, keepalive and timeouts |
| Ciphers | The key exchange, host key, cipher, MAC and compression algorithms to allow; an empty list leaves the choice to ssh |
| Colors | The colour scheme of the profile's tabs |
| Login scripts | Text to send when the output shows an expected string |
| Input | What the backspace key sends |

Connections are made by the system's `ssh`. What it asks (a password, a key's passphrase, a one-time code, whether to trust a host key) is shown in a dialog of ZapNG's, where a password or passphrase can be remembered in the system keychain. When a host's key differs from the one known, ZapNG shows both fingerprints and connects only once you accept the new key.

A connected tab has a toolbar in a row above the terminal that names the host and reconnects, opens the host's files over SFTP, and lists the forwarded ports, where a forward can be added to or removed from the running session; its pin hides it until the pointer reaches the top of the tab. Its zmx button lists the host's zmx sessions, marking the one the tab is in, with each session's clients, foreground program, working directory and age: a click moves the tab into a session, and a session's buttons open it in a new tab, detach its other clients (zmx detaches them all, and the tab attaches again by itself) or end it after asking. Below the list, a name typed and Create and attach starts a new session in the tab. The list goes over the tab's own connection, without logging in again. When a session ends, the tab stays, closes or reconnects as the profile says. By default a tab whose connection is lost connects again by itself, waiting a little longer after each failed attempt (1 s at first, at most 30 s), until a connection opens, and gets back into the zmx session the tab was attached to (the one zmx last reported, also one switched to by hand; a session the user detached from is not attached again); the toolbar counts down to the next attempt, any key connects at once, and Esc, Ctrl-C or Stop reconnecting leaves the tab at its local shell. A tab closes only when its session is ended from inside, with `exit` or Ctrl-D.

The port forwarding panel, beside the profile tree in the left panel, lists every port ZapNG forwards. Persistent forwards come first: each runs an `ssh` of its own in the background, belongs to no tab and lasts until you stop it. Each shows whether it is connecting, forwarding or reconnecting, or the error that stopped it (a local port already in use, a login refused); opened, it shows what its `ssh` prints as it runs, and buttons to start, stop, restart or remove it. A forward that loses its connection connects again by itself, waiting a little longer after each attempt (1 s at first, at most 60 s). When ZapNG quits, the persistent forwards stop and stay listed, to be started again by hand. The + button makes a new one to a profile or a `user@host`. An `ssh` typed into a local shell that does nothing but forward ports (`ssh -N -L 8080:localhost:80 web-1`, also with `-f`) becomes such a forward instead of running in the tab: the terminal shows a short block with its title and whether it stands, which opens to the same details. Below come the ports each tab's connection forwards, under the tab's name: they end with their tab, and each can be made persistent or removed.

Beyond the settings named above, a profile can have:

- a zmx session, attached to after login, so that a restored tab comes back to the same shell;
- a shared credential, a user name with a password or a key that several profiles use;
- the root password, typed for you when `su` asks for it on that host.

The profiles are stored in `ssh-profiles.toml` beside the settings files, their passwords and passphrases in the system keychain. Settings > Cloud Sync can keep the profiles and their secrets in a secret gist, encrypted.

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

On macOS, ZapNG offers to open folders, shell scripts and executables, and claims no text or source files. If your
Mac opens such files (yaml, json, Markdown, source code) with ZapNG, this hands them back to an editor, the first
installed of VSCodium, Visual Studio Code, Cursor, Zed, Sublime Text, BBEdit and TextEdit, or the one you name with
`--to <BUNDLE_ID>` after `bash -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/q0wkp/zap-ng/main/script/macos/reset_file_associations | bash
```

Windows is intentionally not supported, since I don't use ZapNG on Windows. If you want Windows support back, you
are welcome to do it in a fork of your own: [WINDOWS_REMOVAL.csv](WINDOWS_REMOVAL.csv) lists the commits and pull
requests that removed the Windows code and, for each file, where the commit changed it, which you may find helpful.
The places are the hunks of the commit's diff (`-<line>,<count> +<line>,<count>`, as `git show <commit> -- <file>`
prints them); the Note column says when they refer to another commit.

## Changes from the Original Zap

[CHANGES.tsv](CHANGES.tsv) lists what this project changed since [zerx-lab/zap](https://github.com/zerx-lab/zap) as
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
| [warp-proto-apis](https://github.com/warpdotdev/warp-proto-apis) | Vendored in `lib/warp-proto-apis` | [AGPL-3.0-only](lib/warp-proto-apis/LICENSE.md) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |

All other code in this repository, including changes made to the code 
above, is licensed under the GNU Affero General Public License, Version 3. The commit history of 
this repository, together with snippets and file headers marked in the 
source files, identifies which code belongs to which project. Files that 
contain code from more than one project are subject to all applicable 
licenses. Contributions to this repository are accepted only under the 
GNU Affero General Public License, Version 3 ("inbound = outbound" principle).

## Author

Tianyu (Sky) Lu
