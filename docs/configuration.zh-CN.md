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

“设置 > 外观 > 主题”把主题分在两个标签页里。**ZapNG** 页是内置主题和你的自定义主题（见下文）。**Tabby** 页是 Tabby 终端的 193 套终端配色，ZapNG 把每一套做成完整的主题，浅色配色得到浅色界面。搜索只在当前标签页里找。

## 后备字体

终端字体里没有的字符，例如中文、日文和韩文，先用后备字体列表里第一个有这个字的字体显示，都没有时才交给系统自己的后备字体。例如要同时用 JetBrains Mono 和更纱黑体，就把终端字体设为 JetBrains Mono，再在“设置 > 外观 > 后备字体”里加上 Sarasa Mono SC。字体从已安装的字体里添加，可以上移、下移和删除；没有安装的字体会标出来，显示时跳过。这个列表存在 `zap-ng.toml` 的 `appearance.text.fallback_font_names` 里，只用于终端的输出，不用于输入框和界面文字。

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
