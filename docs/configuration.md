# Configuration

<p align="right">
    <strong>English</strong> | <a href="./configuration.zh-CN.md">中文</a>
</p>

## The settings files

ZapNG keeps its settings in two files in the same directory, `~/.config/zap-ng` on Linux and `~/.zap-ng` on macOS:

| File | Holds |
|------|-------|
| `settings.toml` | The settings Warp has, under the paths Warp gives them, so that the file stays interchangeable with Warp's |
| `zap-ng.toml` | The settings only ZapNG has (model providers, BYOP, CLI agents, the interface language and fonts, the proxy, SSH sessions, sync, updates), and what concerns plugins and the log files' size |

Both files are watched: a change takes effect without a restart.

Everything in the two files can also be set in the settings window. [Plugins](plugins.md#the-plugin-settings) says how to restore the factory settings.

## Interface language

The interface is available in English, Chinese, Japanese and Russian. It follows the system's language until you choose one in Settings > Appearance; some texts change at once, and all of them after a restart.

<a id="custom-themes"></a>

## Custom themes

A theme is a YAML file. Put it into the themes directory and restart ZapNG; the theme then appears in Settings > Appearance > Themes.

| System | Themes directory |
|--------|------------------|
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

The colours above are only an example. `details` is `darker` for a dark theme and `lighter` for a light one. The [`themes/`](../themes) directory of the repository holds complete themes to start from.

## Log files

The log file is rotated once it reaches 50 MB, also while ZapNG keeps running, and the oldest log files are deleted so that all of them together take at most 500 MB. `zap-ng.toml` changes both limits, in megabytes; a change takes effect at the next start, and `0` turns a limit off:

```toml
[logging]
max_file_size_mb = 50
max_total_size_mb = 500
```
