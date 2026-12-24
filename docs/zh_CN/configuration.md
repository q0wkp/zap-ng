# 设置

<p align="right">
    <a href="../configuration.md">English</a> | <strong>中文</strong>
</p>

## 设置文件

ZapNG 的设置保存在同一目录下的两个文件里，这个目录在 Linux 上是 `${XDG_CONFIG_HOME:-~/.config}/zap-ng`，在 macOS 上是 `~/.zap-ng`。

| 文件 | 内容 |
|------|------|
| `settings.toml` | Warp 也有的设置，路径与 Warp 的 `settings.toml` 相同 |
| `zap-ng.toml` | 只有 ZapNG 才有的设置（模型服务商、BYOP、CLI agent、界面语言和字体、代理、SSH、同步、更新），各个插件的开关和设置，以及日志文件的大小上限 |

改动任何一个文件都无需重启即可生效。其中大部分设置也可以在设置窗口里改，少数几项只能在文件里改，例如下文的日志上限。

恢复出厂设置的办法见[插件](plugins.md#the-plugin-settings)。

## 界面语言

界面有英文、中文、日文和俄文。在“设置 > 外观”里选定语言之前，界面跟随系统语言；选定后一部分文字立即切换，重启后全部切换。在 ZapNG 重启之前，这项设置下方会有提示说明这一点；切换语言时还会弹出一次对话框，勾选其中的“不再显示”即可关闭该对话框。

## 已记住的选择

“设置 > 已记住的选择”列出 ZapNG 记住的选择，包括勾选过的“不再显示”、关掉的横幅和提示，以及选过的“始终允许”：

| 分组 | 内容 |
|-------|-------|
| 确认 | 已关掉的询问：退出前、快速点击关闭标签页前、重新连接 SSH 会话前、[Zap 导入](importing-from-zap.md)时的询问，以及切换语言后的对话框 |
| 权限 | 不经询问就允许的操作：终端程序访问剪贴板、AWS Bedrock 登录命令，以及智能体配置里的读取文件、向运行中的命令写入、不提问直接继续 |
| 按主机 | 为某台主机选定的 SSH 扩展，以及在这台主机上关掉的 CLI 智能体插件提示 |
| 横幅与提示 | 已关掉的横幅、提示和功能介绍 |

某一行记住了选择时，行尾有“恢复询问”或“恢复显示”按钮，点击后这项选择就被清除；“全部恢复…”在确认后清除全部选择。其他设置页面上的开关读写的是同一份值。恢复后的横幅会在下次遇到相应情况时出现，有些要到新会话或重启后才出现。

有三样东西在别处管理：保存的 SSH 密码在 SSH 配置编辑器里，已接受的主机密钥在 ssh 的 `known_hosts` 里，被忽略的建议只要再运行一次那条命令就会恢复。

## 主题

“设置 > 外观 > 主题”把主题分在两个标签页里，搜索只在当前标签页里找。

| 标签页 | 内容 |
|--------|------|
| ZapNG | 内置主题和你的[自定义主题](#自定义主题) |
| Tabby | Tabby 终端的 193 套终端配色，每一套都做成了完整的主题，强调色取配色里的蓝色，面板、菜单和当前标签页取背景色的深浅变化 |

## 后备字体

字体里没有的字符（例如中文），由后备字体列表里第一个有这个字符的字体显示。列表里的字体都没有时，才交给系统自己的后备字体。

“设置 > 外观”里有两个列表，分别放在对应的字体下面。即使两种字体相同，它们也各管各的文字。

| 列表 | 用于 | 在 `zap-ng.toml` 里的路径 |
|------|------|---------------------------|
| 终端字体下面的“后备字体” | 使用终端字体或智能体字体的文字，也就是终端的输出、输入框和智能体的回复 | `appearance.text.fallback_font_names` |
| UI 字体下面的“UI 后备字体” | 菜单、标签页、设置等界面文字 | `appearance.text.ui_fallback_font_names` |

例如要搭配 JetBrains Mono 和更纱黑体，就把终端字体设为 JetBrains Mono，再在它的后备字体里加上 Sarasa Mono SC。想让界面里的中文也用更纱黑体，就在 UI 后备字体里加上 Sarasa Gothic SC。

列表里没有安装的字体会标上“未安装”，显示时跳过。

<a id="custom-themes"></a>

## 自定义主题

一个主题就是主题目录里的一个 YAML 文件，它会出现在“设置 > 外观 > 主题”的 ZapNG 页里。

| 系统 | 主题目录 |
|------|----------|
| macOS | `~/.zap-ng/themes/` |
| Linux | `${XDG_DATA_HOME:-~/.local/share}/zap-ng/themes/` |

```yaml
name: <Theme name>
accent: '#61afef'
background: '#282c34'
foreground: '#abb2bf'
details: darker
terminal_colors:
  normal:
    black: '#282c34'
    red: '#e06c75'
    green: '#98c379'
    yellow: '#e5c07b'
    blue: '#61afef'
    magenta: '#c678dd'
    cyan: '#56b6c2'
    white: '#abb2bf'
  bright:
    black: '#5c6370'
    red: '#e06c75'
    green: '#98c379'
    yellow: '#e5c07b'
    blue: '#61afef'
    magenta: '#c678dd'
    cyan: '#56b6c2'
    white: '#ffffff'
```

上面的颜色只是示例。深色主题的 `details` 写 `darker`，浅色主题写 `lighter`。仓库的 [`themes/`](../../themes) 目录里有完整的主题，可以拿来改。

## 代理

“设置 > 网络”决定 ZapNG 的所有网络请求走哪个代理：

| 模式 | 代理 |
|------|------|
| 系统代理（默认） | 使用环境变量 `HTTP_PROXY`、`HTTPS_PROXY`、`ALL_PROXY` 和 `NO_PROXY` 中指定的代理；在 macOS 上，还会使用系统设置中的代理 |
| 自定义 | 使用你输入的 URL 所指定的 HTTP、HTTPS 或 SOCKS 代理，例外列表中的主机除外 |
| 关闭 | 无论环境如何设置，都不使用代理 |

发往本机的请求从不经过代理。修改后，新建立的连接立即生效；已经建立的连接（例如 MCP 服务器的连接）会继续使用原来的代理，直到重新连接。

ZapNG 的 Git 按钮会调用 `git` 和 `gh`，这两个程序也遵循这项代理设置，但规则有两个例外：Git 配置中的 `http.proxy` 会优先生效；在“系统代理”模式下，它们无法获取 macOS 系统设置中的代理。

在终端中运行的程序、由命令启动的 MCP 服务器、Claude Code 和 Codex 等 agent，以及 SSH，都各自使用自己的设置；SSH 的代理包含在 [配置](ssh.md) 中。

## 日志文件

日志文件达到 50 MB 就会轮转，ZapNG 运行期间也一样。最旧的日志文件会被删除，使全部日志文件合计不超过 500 MB。

这两个上限在 `zap-ng.toml` 里设置，单位是 MB。`0` 表示不设上限，改动在下次启动时生效。

```toml
[logging]
max_file_size_mb = 50
max_total_size_mb = 500
```
