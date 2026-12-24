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

## 日志文件

日志文件达到 50 MB 就会轮转，ZapNG 运行期间也一样。最旧的日志文件会被删除，使全部日志文件合计不超过 500 MB。

这两个上限在 `zap-ng.toml` 里设置，单位是 MB。`0` 表示不设上限，改动在下次启动时生效。

```toml
[logging]
max_file_size_mb = 50
max_total_size_mb = 500
```
