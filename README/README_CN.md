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

- [功能特性](#功能特性)
- [安装](#安装)
- [快速上手](#快速上手)
- [文档](#文档)
- [免责声明](#免责声明)
- [许可证](#许可证)
- [作者](#作者)

## 功能特性

- **自己的模型提供商**：智能体使用你配置的提供商，包括 Ollama。见[智能体](../docs/agents.zh-CN.md)。
- **其他厂商的 CLI agent**：它们使用 ZapNG 的智能体界面；MCP 服务器也可以用，包括其他智能体已经配置好的。见[智能体](../docs/agents.zh-CN.md)。
- **SSH 配置**：主机按分组保存，带 SFTP 文件浏览、端口转发、跳板机和 zmx 会话，主机上还有一个为智能体服务的扩展。见 [SSH](../docs/ssh.zh-CN.md)。
- **防手滑的终端**：点得太快时会先询问的关闭按钮，路径的图片预览，长命令结束时的通知。见[终端](../docs/terminal.zh-CN.md)。
- **插件**：在沙箱里运行的 WebAssembly 组件。见[插件](../docs/plugins.zh-CN.md)。
- **通过你自己的存储同步的 Drive**：工作流、笔记本等内容在离开你的设备之前就已加密。见 [Drive](../docs/drive.zh-CN.md)。
- **迁移时什么都不丢**：可以从 [Zap](../docs/importing-from-zap.zh-CN.md) 和 [Warp](../docs/migrate-from-warp.zh-CN.md) 导入，Warp 做的修复也会移植过来。见[关于项目](../docs/project.zh-CN.md)。
- **界面语言**：英文、中文、日文和俄文。

## 安装

从[最新的 release](https://github.com/q0wkp/zap-ng/releases/latest) 下载适合你系统的文件：macOS（aarch64 和 x86_64）用 DMG，Linux（x86_64）用 AppImage 或 `.deb`、`.rpm`、`.pkg.tar.zst` 包。之后 ZapNG 会从带签名的 release 更新自己。详情见[安装](../docs/installation.zh-CN.md)。

## 快速上手

1. 启动 ZapNG。它不需要账号。
2. 在设置的“提供商”页面里添加一个模型提供商，让智能体有模型可用。
3. 打开左侧面板里的 SSH 配置，连接你的主机；`~/.ssh/config` 里的主机已经列在里面。

[快速上手](../docs/getting-started.zh-CN.md)把最初的几步逐一讲了一遍。

## 文档

文档在 [`docs/`](../docs/README.zh-CN.md) 里：

| 页面 | 内容 |
|------|------|
| [安装](../docs/installation.zh-CN.md) | 支持的系统、发布文件、更新 |
| [快速上手](../docs/getting-started.zh-CN.md) | 第一次启动和最先要设置的东西 |
| [设置](../docs/configuration.zh-CN.md) | 设置文件、主题、后备字体、界面语言、日志文件 |
| [终端](../docs/terminal.zh-CN.md) | shell、标签页、图片预览、通知、启动配置 |
| [Warpify](../docs/warpify.zh-CN.md) | 子 shell 和 SSH 会话里的 shell 集成 |
| [SSH](../docs/ssh.zh-CN.md) | SSH 配置和 SSH 扩展 |
| [智能体](../docs/agents.zh-CN.md) | 模型提供商、CLI agent、MCP 服务器 |
| [Drive](../docs/drive.zh-CN.md) 和 [Drive 同步](../docs/drive-sync.md) | Drive 对象、导入文件、在设备之间同步 |
| [插件](../docs/plugins.zh-CN.md) | 编写和设置插件 |
| [从 Zap 导入](../docs/importing-from-zap.zh-CN.md)、[从 Warp 迁移](../docs/migrate-from-warp.zh-CN.md) | 接手已有的设置 |
| [故障排查](../docs/troubleshooting.zh-CN.md) | 出问题时怎么办 |
| [关于项目](../docs/project.zh-CN.md) | ZapNG 的来历和它改了什么 |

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
| [Warp](https://github.com/warpdotdev/warp) UI framework | Forked from, in `crates/zap_ng_ui` and `crates/zap_ng_ui_core` | [MIT](../LICENSES/Warp-MIT.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [Zap](https://github.com/zerx-lab/zap) | Forked from | [AGPL-3.0-only](../LICENSES/Warp-AGPL-3.0-only.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [grizmin/zap](https://github.com/grizmin/zap) | Cherry-picked commits | [AGPL-3.0-only](../LICENSES/Warp-AGPL-3.0-only.txt) | Copyright (C) 2020-2026 Denver Technologies, Inc. | Yes |
| [Alacritty](https://github.com/alacritty/alacritty) | Copied into the terminal code, in `app/src/terminal` and `crates/warp_terminal/src/model` | [Apache-2.0](../LICENSES/Alacritty-Apache-2.0.txt) | Copyright 2020 The Alacritty Project | Yes |
| [bash-preexec](https://github.com/rcaloras/bash-preexec) | Copied into `app/assets/bundled/bootstrap` | [MIT](../app/assets/bundled/bootstrap/bash-preexec-LICENSE.md) | Copyright (c) 2017 Ryan Caloras and contributors (see https://github.com/rcaloras/bash-preexec) | Yes |
| [GitHub Desktop](https://github.com/desktop/desktop) | Copied into `app/src/code_review/diff_state.rs` | [MIT](../app/src/code_review/GITHUB-DESKTOP-LICENSE) | Copyright (c) GitHub, Inc. | Yes |
| [Reachability](https://github.com/tonymillion/Reachability) | Copied into `crates/warpui/src/platform/mac/objc` | [BSD-2-Clause](../LICENSES/Reachability-BSD-2-Clause.txt) | Copyright (c) 2011, Tony Million. | Yes |
| [tree-sitter-ruby](https://github.com/tree-sitter/tree-sitter-ruby) | Copied into `crates/languages/grammars/ruby/locals.scm` | [MIT](../LICENSES/tree-sitter-ruby-MIT.txt) | Copyright (c) 2016 Rob Rix | No |
| [Windows Terminal](https://github.com/microsoft/terminal) | Copied into `crates/warpui/src/rendering/wgpu/shaders/glyph_shader.wgsl` | [MIT](../LICENSES/WindowsTerminal-MIT.txt) | Copyright (c) Microsoft Corporation. | Yes |
| [Claude API skill](https://github.com/anthropics/skills) | Vendored in `resources/bundled/skills/claude-api` | [Apache-2.0](../resources/bundled/skills/claude-api/LICENSE.txt) | Copyright 2026 Anthropic, PBC. | No |
| [Hack](https://github.com/source-foundry/Hack) | Vendored in `app/assets/bundled/fonts/hack` | [MIT AND Bitstream-Vera](../app/assets/bundled/fonts/hack/LICENSE.md) | Copyright (c) 2018 Source Foundry Authors<br>Copyright (c) 2003 Bitstream Inc. | No |
| [models.dev](https://github.com/anomalyco/models.dev) | Vendored in `app/resources/models_dev` | [MIT](../app/resources/models_dev/LICENSE) | Copyright (c) 2025 models.dev | No |
| [Roboto](https://github.com/googlefonts/roboto-3-classic) | Vendored in `app/assets/bundled/fonts/roboto` | [OFL-1.1](../app/assets/bundled/fonts/roboto/LICENSE.txt) | Copyright 2011 The Roboto Project Authors (https://github.com/googlefonts/roboto-classic) | No |
| [rust-genai](https://github.com/jeremychone/rust-genai) | Vendored in `lib/rust-genai` | [MIT OR Apache-2.0](../lib/rust-genai/LICENSE-MIT) | Copyright (c) 2025 Jeremy Chone | Yes |
| [skill-creator skill](https://github.com/anthropics/skills) | Vendored in `resources/bundled/skills/create-skill` | [Apache-2.0](../resources/bundled/skills/create-skill/LICENSE.txt) | Copyright 2026 Anthropic, PBC. | No |
| [Tabby](https://github.com/Eugeny/tabby) color schemes | Vendored in `app/resources/tabby_color_schemes` | [MIT](../app/resources/tabby_color_schemes/LICENSE) | Copyright (c) 2017 Tabby Developers | Yes |

All other code in this repository, including changes made to the code 
above, is licensed under the GNU Affero General Public License, Version 3. The commit history of 
this repository, together with snippets and file headers marked in the 
source files, identifies which code belongs to which project. Files that 
contain code from more than one project are subject to all applicable 
licenses. Contributions to this repository are accepted only under the 
GNU Affero General Public License, Version 3 ("inbound = outbound" principle).

## 作者

q0wkp
