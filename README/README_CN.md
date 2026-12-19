<p align="center">
  <img src="../assets/zap-ng-logo.svg" alt="ZapNG logo" width="96">
</p>

# ZapNG

<p align="right">
    <a href="../README.md">English</a> | <strong>中文</strong>
</p>

[![License](https://img.shields.io/badge/License-AGPL%20v3%20AND%20Apache%202.0%20AND%20OFL--1.1%20AND%20Bitstream--Vera-blue.svg)](#许可证)
[![Release](https://img.shields.io/github/v/release/q0wkp/zap-ng)](https://github.com/q0wkp/zap-ng/releases/latest)

ZapNG 是一个本地优先的智能体终端，支持 Linux 和 macOS，由 [Warp](https://github.com/warpdotdev/warp) 分支而来。

## 目录

- [概述](#概述)
- [功能特性](#功能特性)
- [安装](#安装)
- [快速上手](#快速上手)
- [文档](#文档)
- [免责声明](#免责声明)
- [许可证](#许可证)
- [作者](#作者)

## 概述

ZapNG 最初是我自己构建的 [zerx-lab/zap](https://github.com/zerx-lab/zap)，也就是原版 Zap：一个不依赖 Warp 云服务的 Warp 分支。原作者在 2026-11-17 归档了那个仓库，此后本项目独立开发；2026-11-19 之前它叫 Zap。

ZapNG 的目标是成为 Warp 的超集（Zap 有意移除的 Warp 功能除外）：它新增的东西在设置和代码上都与 Warp 原有的部分分开，以便继续吸收 Warp 的修复。

## 功能特性

- **[智能体](../docs/zh_CN/agents.md)**：用你自己的模型提供商（包括 Ollama）、其他厂商的 CLI agent 和 MCP 服务器。
- **[SSH 配置](../docs/zh_CN/ssh.md)**：主机分组保存，带 SFTP 文件浏览、端口转发、跳板机、zmx 会话和主机上的 SSH 扩展。
- **[终端](../docs/zh_CN/terminal.md)**：图片路径可以预览，长命令结束时发通知，关闭按钮点得太快会先询问。
- **[插件](../docs/zh_CN/plugins.md)**：在沙箱里运行的 WebAssembly 组件。
- **[Drive](../docs/zh_CN/drive.md)**：工作流、笔记本等内容，可以经你自己的存储[同步](../docs/zh_CN/drive-sync.md)，离开设备前先加密。
- **导入**：可以从 [Zap](../docs/zh_CN/importing-from-zap.md) 和 [Warp](../docs/zh_CN/migrate-from-warp.md) 导入。
- **界面语言**：英文、中文、日文和俄文。

## 安装

从[最新的 release](https://github.com/q0wkp/zap-ng/releases/latest) 下载适合你系统的文件：macOS（aarch64 和 x86_64）用 DMG，Linux（x86_64）用 AppImage 或 `.deb`、`.rpm`、`.pkg.tar.zst` 包。之后 ZapNG 会从带签名的 release 更新自己。详情见[安装](../docs/zh_CN/installation.md)。

## 快速上手

1. 启动 ZapNG。它不需要账号。
2. 在设置的“提供商”页面里添加一个模型提供商，让智能体有模型可用。
3. 打开左侧面板里的“SSH 配置”，连接你的主机；`~/.ssh/config` 里的主机已经列在里面。

最初的几步在[快速上手](../docs/zh_CN/getting-started.md)里有完整的说明。

## 文档

全部页面列在 [`docs/`](../docs/README/README_CN.md) 里。[CHANGELOG.tsv](../CHANGELOG.tsv) 列出了在原版 Zap 上做的改动，[WINDOWS_REMOVAL.csv](../WINDOWS_REMOVAL.csv) 列出了移除 Windows 代码的提交。

## 免责声明

This project is not affiliated with, endorsed by, or sponsored by Denver Technologies, Inc. "Warp" is a trademark of Denver Technologies, Inc. and is referenced here solely for descriptive purposes.

This project is not affiliated with, endorsed by, or sponsored by Zap or its maintainers. "Zap" refers to the software developed by zerx-lab (https://github.com/zerx-lab/zap) and is referenced here solely for descriptive purposes.

The ZapNG logo is a modified version of the Zap logo, which the authors of Zap (https://github.com/zerx-lab/zap) distributed under the GNU Affero General Public License, version 3 (AGPL-3.0-only); its colours were changed and it was set on a dark tile.

## 许可证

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
| [Warp](https://github.com/warpdotdev/warp) | Forked from<br>Cherry-picked commits | [AGPL-3.0-only](../LICENSES/Warp-AGPL-3.0-only.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [Warp](https://github.com/warpdotdev/warp) UI framework | Forked from, in `crates/warpui` and `crates/warpui_core` | [MIT](../LICENSES/Warp-MIT.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [Zap](https://github.com/zerx-lab/zap) | Forked from | [AGPL-3.0-only](../LICENSES/Warp-AGPL-3.0-only.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [grizmin/zap](https://github.com/grizmin/zap) | Cherry-picked commits | [AGPL-3.0-only](../LICENSES/Warp-AGPL-3.0-only.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [Alacritty](https://github.com/alacritty/alacritty) | Copied into the terminal code, in `app/src/terminal` and `crates/warp_terminal/src/model` | [Apache-2.0](../LICENSES/Alacritty-Apache-2.0.txt) | Copyright 2020 The Alacritty Project | Yes |
| [bash-preexec](https://github.com/rcaloras/bash-preexec) | Copied into `app/assets/bundled/bootstrap` | [MIT](../app/assets/bundled/bootstrap/bash-preexec-LICENSE.md) | Copyright (c) 2017 Ryan Caloras and contributors (see https://github.com/rcaloras/bash-preexec) | Yes |
| [GitHub Desktop](https://github.com/desktop/desktop) | Copied into `app/src/code_review/diff_state.rs` | [MIT](../app/src/code_review/GITHUB-DESKTOP-LICENSE) | Copyright (c) GitHub, Inc. | Yes |
| [Reachability](https://github.com/tonymillion/Reachability) | Copied into `crates/warpui/src/platform/mac/objc` | [BSD-2-Clause](../LICENSES/Reachability-BSD-2-Clause.txt) | Copyright (c) 2011, Tony Million. | Yes |
| [tree-sitter-ruby](https://github.com/tree-sitter/tree-sitter-ruby) | Copied into `crates/languages/grammars/ruby/locals.scm` | [MIT](../LICENSES/tree-sitter-ruby-MIT.txt) | Copyright (c) 2016 Rob Rix | No |
| [Windows Terminal](https://github.com/microsoft/terminal) | Copied into `crates/warpui/src/rendering/wgpu/shaders/glyph_shader.wgsl` | [MIT](../LICENSES/WindowsTerminal-MIT.txt) | Copyright (c) Microsoft Corporation. | Yes |
| [Claude API skill](https://github.com/anthropics/skills) | Vendored in `resources/bundled/skills/claude-api` | [Apache-2.0](../resources/bundled/skills/claude-api/LICENSE.txt) | Copyright 2026 Anthropic, PBC. | No |
| [color](https://github.com/Qix-/color) | Translated into `app/src/themes/zap_ng_tabby_interface.rs` | [MIT](../LICENSES/color-MIT.txt) | Copyright (c) 2012 Heather Arthur | Yes |
| [color-convert](https://github.com/Qix-/color-convert) | Translated into `app/src/themes/zap_ng_tabby_interface.rs` | [MIT](../LICENSES/color-convert-MIT.txt) | Copyright (c) 2011-2016 Heather Arthur <fayearthur@gmail.com> | Yes |
| [Hack](https://github.com/source-foundry/Hack) | Vendored in `app/assets/bundled/fonts/hack` | [MIT AND Bitstream-Vera](../app/assets/bundled/fonts/hack/LICENSE.md) | Copyright (c) 2018 Source Foundry Authors<br>Copyright (c) 2003 Bitstream Inc. | No |
| [models.dev](https://github.com/anomalyco/models.dev) | Vendored in `app/resources/models_dev` | [MIT](../app/resources/models_dev/LICENSE) | Copyright (c) 2025 models.dev | No |
| [Roboto](https://github.com/googlefonts/roboto-3-classic) | Vendored in `app/assets/bundled/fonts/roboto` | [OFL-1.1](../app/assets/bundled/fonts/roboto/LICENSE.txt) | Copyright 2011 The Roboto Project Authors (https://github.com/googlefonts/roboto-classic) | No |
| [rust-genai](https://github.com/jeremychone/rust-genai) | Vendored in `lib/rust-genai` | [MIT OR Apache-2.0](../lib/rust-genai/LICENSE-MIT) | Copyright (c) 2025 Jeremy Chone | Yes |
| [skill-creator skill](https://github.com/anthropics/skills) | Vendored in `resources/bundled/skills/create-skill` | [Apache-2.0](../resources/bundled/skills/create-skill/LICENSE.txt) | Copyright 2026 Anthropic, PBC. | No |
| [Tabby](https://github.com/Eugeny/tabby) color schemes | Vendored in `app/resources/tabby_color_schemes` | [MIT](../app/resources/tabby_color_schemes/LICENSE) | Copyright (c) 2017 Tabby Developers | Yes |
| [Tabby](https://github.com/Eugeny/tabby) theme colors | Translated into `app/src/themes/zap_ng_tabby_interface.rs`, copied into `script/tabby_interface_colors.js` | [MIT](../app/resources/tabby_color_schemes/LICENSE) | Copyright (c) 2017 Tabby Developers | Yes |
| [warp-proto-apis](https://github.com/warpdotdev/warp-proto-apis) | Vendored in `lib/warp-proto-apis` | [AGPL-3.0-only](../lib/warp-proto-apis/LICENSE.md) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |

All other code in this repository, including changes made to the code 
above, is licensed under the GNU Affero General Public License, Version 3. The commit history of 
this repository, together with snippets and file headers marked in the 
source files, identifies which code belongs to which project. Files that 
contain code from more than one project are subject to all applicable 
licenses. Contributions to this repository are accepted only under the 
GNU Affero General Public License, Version 3 ("inbound = outbound" principle).

## 作者

q0wkp
