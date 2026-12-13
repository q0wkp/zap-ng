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

- [Features](#features)
- [Installation](#installation)
- [Quick Start](#quick-start)
- [Documentation](#documentation)
- [Disclaimer](#disclaimer)
- [License](#license)
- [Author](#author)

## Features

- **Your own model providers**: agents talk to the providers you configure, Ollama included. See [Agents](docs/agents.md).
- **Other vendors' CLI agents** with ZapNG's agent interface, and MCP servers, also those other agents have configured. See [Agents](docs/agents.md).
- **SSH profiles**: hosts kept in groups, with a file browser over SFTP, port forwarding, jump hosts and zmx sessions, and an extension on the host that serves the agent. See [SSH](docs/ssh.md).
- **A terminal that guards against slips**: close buttons that ask after a click that came too fast, image previews for paths, notifications when a long command ends. See [The terminal](docs/terminal.md).
- **Plugins**: WebAssembly components that run in a sandbox. See [Plugins](docs/plugins.md).
- **Drive, synced through storage you own**: workflows, notebooks and more, encrypted before they leave your device. See [Drive](docs/drive.md).
- **Nothing lost on the way in**: imports from [Zap](docs/importing-from-zap.md) and from [Warp](docs/migrate-from-warp.md), and fixes Warp makes are ported. See [The project](docs/project.md).
- **Interface languages**: English, Chinese, Japanese and Russian.

## Installation

Download the file for your system from the [latest release](https://github.com/q0wkp/zap-ng/releases/latest): a DMG for macOS (aarch64 and x86_64), an AppImage or a `.deb`, `.rpm` or `.pkg.tar.zst` package for Linux (x86_64). ZapNG then updates itself from its signed releases. [Installation](docs/installation.md) has the details.

## Quick Start

1. Start ZapNG. It needs no account.
2. Add a model provider in the Providers page of the settings, so that the agents have a model.
3. Open the SSH profiles in the left panel to connect to your hosts; those of `~/.ssh/config` are already listed.

[Getting started](docs/getting-started.md) goes through the first steps one by one.

## Documentation

The documentation is in [`docs/`](docs/README.md):

| Page | Holds |
|------|-------|
| [Installation](docs/installation.md) | Systems, release files, updates |
| [Getting started](docs/getting-started.md) | The first start and the first things to set up |
| [Configuration](docs/configuration.md) | Settings files, themes, fallback fonts, interface language, log files |
| [The terminal](docs/terminal.md) | Shells, tabs, image previews, notifications, launch configurations |
| [Terminal performance](docs/performance.md) | How output is handled quickly, the comparison with Ghostty and Alacritty |
| [Warpify](docs/warpify.md) | Shell integration in subshells and SSH sessions |
| [SSH](docs/ssh.md) | SSH profiles and the SSH extension |
| [Agents](docs/agents.md) | Model providers, CLI agents, MCP servers |
| [Drive](docs/drive.md) and [Drive sync](docs/drive-sync.md) | Drive objects, importing files, syncing between devices |
| [Plugins](docs/plugins.md) | Writing and configuring plugins |
| [Importing from Zap](docs/importing-from-zap.md), [Migrating from Warp](docs/migrate-from-warp.md) | Taking over an earlier setup |
| [Troubleshooting](docs/troubleshooting.md) | When something does not work |
| [The project](docs/project.md) | Where ZapNG comes from and what it changed |

## Disclaimer

This project is not affiliated with, endorsed by, or sponsored by Denver Technologies, Inc. "Warp" is a trademark of Denver Technologies, Inc. and is referenced here solely for descriptive purposes.

This project is not affiliated with, endorsed by, or sponsored by Zap or its maintainers. "Zap" refers to the software developed by zerx-lab (https://github.com/zerx-lab/zap) and is referenced here solely for descriptive purposes.

The ZapNG logo is a modified version of the Zap logo, which the authors of Zap (https://github.com/zerx-lab/zap) distributed under the GNU Affero General Public License, version 3 (AGPL-3.0-only); its colours were changed and it was set on a dark tile.

## License

Copyright 2026 q0wkp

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
| [color](https://github.com/Qix-/color) | Translated into `app/src/themes/zap_ng_tabby_interface.rs` | [MIT](LICENSES/color-MIT.txt) | Copyright (c) 2012 Heather Arthur | Yes |
| [color-convert](https://github.com/Qix-/color-convert) | Translated into `app/src/themes/zap_ng_tabby_interface.rs` | [MIT](LICENSES/color-convert-MIT.txt) | Copyright (c) 2011-2016 Heather Arthur <fayearthur@gmail.com> | Yes |
| [Hack](https://github.com/source-foundry/Hack) | Vendored in `app/assets/bundled/fonts/hack` | [MIT AND Bitstream-Vera](app/assets/bundled/fonts/hack/LICENSE.md) | Copyright (c) 2018 Source Foundry Authors<br>Copyright (c) 2003 Bitstream Inc. | No |
| [models.dev](https://github.com/anomalyco/models.dev) | Vendored in `app/resources/models_dev` | [MIT](app/resources/models_dev/LICENSE) | Copyright (c) 2025 models.dev | No |
| [Roboto](https://github.com/googlefonts/roboto-3-classic) | Vendored in `app/assets/bundled/fonts/roboto` | [OFL-1.1](app/assets/bundled/fonts/roboto/LICENSE.txt) | Copyright 2011 The Roboto Project Authors (https://github.com/googlefonts/roboto-classic) | No |
| [rust-genai](https://github.com/jeremychone/rust-genai) | Vendored in `lib/rust-genai` | [MIT OR Apache-2.0](lib/rust-genai/LICENSE-MIT) | Copyright (c) 2025 Jeremy Chone | Yes |
| [skill-creator skill](https://github.com/anthropics/skills) | Vendored in `resources/bundled/skills/create-skill` | [Apache-2.0](resources/bundled/skills/create-skill/LICENSE.txt) | Copyright 2026 Anthropic, PBC. | No |
| [Tabby](https://github.com/Eugeny/tabby) color schemes | Vendored in `app/resources/tabby_color_schemes` | [MIT](app/resources/tabby_color_schemes/LICENSE) | Copyright (c) 2017 Tabby Developers | Yes |
| [Tabby](https://github.com/Eugeny/tabby) theme colors | Translated into `app/src/themes/zap_ng_tabby_interface.rs`, copied into `script/tabby_interface_colors.js` | [MIT](app/resources/tabby_color_schemes/LICENSE) | Copyright (c) 2017 Tabby Developers | Yes |
| [warp-proto-apis](https://github.com/warpdotdev/warp-proto-apis) | Vendored in `lib/warp-proto-apis` | [AGPL-3.0-only](lib/warp-proto-apis/LICENSE.md) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |

All other code in this repository, including changes made to the code 
above, is licensed under the GNU Affero General Public License, Version 3. The commit history of 
this repository, together with snippets and file headers marked in the 
source files, identifies which code belongs to which project. Files that 
contain code from more than one project are subject to all applicable 
licenses. Contributions to this repository are accepted only under the 
GNU Affero General Public License, Version 3 ("inbound = outbound" principle).

## Author

q0wkp
