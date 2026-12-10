# 设置

<p align="right">
    <a href="./configuration.md">English</a> | <strong>中文</strong>
</p>

## 设置文件

ZapNG 的设置保存在同一目录下的两个文件里，Linux 上是 `~/.config/zap-ng`，macOS 上是 `~/.zap-ng`：

| 文件 | 内容 |
|------|------|
| `settings.toml` | Warp 也有的设置，路径与 Warp 的一致，因此这个文件可以和 Warp 的互换 |
| `zap-ng.toml` | 只有 ZapNG 才有的设置（模型服务商、BYOP、CLI agent、界面语言和字体、代理、SSH 管理器、同步、更新），以及与插件有关的内容和日志文件的大小 |

两个文件都被监视：改动无需重启即可生效。

这两个文件里的内容也都可以在设置窗口里修改。恢复出厂设置的办法见[插件](plugins.zh-CN.md#the-plugin-settings)。

## 界面语言

界面有英文、中文、日文和俄文。在“设置 > 外观”里选定语言之前，界面跟随系统语言；选定后一部分文字立即切换，重启后全部切换。

## 主题

“设置 > 外观 > 主题”把主题分在两个标签页里。**ZapNG** 页是内置主题和你的自定义主题（见下文）。**Tabby** 页是 Tabby 终端的 193 套终端配色，ZapNG 把每一套做成完整的主题，浅色配色得到浅色界面，界面的颜色按 Tabby 的界面主题跟随配色时的算法来取。强调色是配色里的蓝色，面板、菜单和当前标签页是背景色的深浅变化。有的配色蓝色和背景太接近而看不清，有的背景是纯黑或纯白而没有更深或更浅的颜色，这时 ZapNG 把颜色调到刚好能分辨为止。搜索只在当前标签页里找。

## 后备字体

一种字体里没有的字符，例如中文、日文和韩文，由它的后备字体列表里第一个有这个字的字体显示，列表里的字体都没有时才交给系统自己的后备字体。后备字体列表有两个，都在“设置 > 外观”里，分别放在对应的字体下面：

- **后备字体**在终端字体下面，用于所有使用终端字体或智能体字体的文字，也就是终端的输出、输入框和智能体的回复。它存在 `zap-ng.toml` 的 `appearance.text.fallback_font_names` 里。
- **UI 后备字体**在 UI 字体下面，用于菜单、标签页、设置等界面文字。它存在 `zap-ng.toml` 的 `appearance.text.ui_fallback_font_names` 里。

即使终端字体和 UI 字体是同一个字体，两个列表也各管各的文字。

例如要同时用 JetBrains Mono 和更纱黑体，就把终端字体设为 JetBrains Mono，再在它的后备字体里加上 Sarasa Mono SC；如果界面里的中文也想用更纱黑体显示，就在 UI 后备字体里加上 Sarasa Gothic SC。字体从已安装的字体里添加，可以上移、下移和删除；没有安装的字体会标出来，显示时跳过。改动立即生效。

<a id="custom-themes"></a>

## 自定义主题

一个主题就是一个 YAML 文件。把它放进主题目录并重启 ZapNG，它就会出现在“设置 > 外观 > 主题”的 ZapNG 页里。

| 系统 | 主题目录 |
|------|----------|
| macOS | `~/.zap-ng/themes/` |
| Linux | `${XDG_DATA_HOME:-~/.local/share}/zap-ng/themes/` |

```yaml
name: <主题名称>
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

上面的颜色只是示例。深色主题的 `details` 写 `darker`，浅色主题写 `lighter`。仓库的 [`themes/`](../themes) 目录里有完整的主题，可以拿来改。

## 日志文件

日志文件达到 50 MB 就会轮转，ZapNG 一直运行时也一样；最旧的日志文件会被删除，使全部日志文件合计不超过 500 MB。这两个上限都可以在 `zap-ng.toml` 里修改，单位是 MB；改动在下次启动时生效，`0` 表示不设上限：

```toml
[logging]
max_file_size_mb = 50
max_total_size_mb = 500
```
