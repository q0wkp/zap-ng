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

## Themes

Settings > Appearance > Themes lists the themes on two tabs. **ZapNG** holds the built-in themes and your custom themes (below). **Tabby** holds the 193 terminal color schemes of the Tabby terminal; ZapNG makes a full theme of each, light schemes giving a light interface, and colors the interface as Tabby does when its own theme follows the color scheme: the accent is the scheme's blue, and panels, menus and the active tab are shades of its background. Where a scheme's blue is too close to its background to be seen, or its background is pure black or white and has no darker or lighter shade, ZapNG moves the color just far enough to tell them apart. The search finds themes on the tab shown.

## Fallback fonts

A font that lacks a character, such as Chinese, Japanese or Korean, hands it to a fallback list: the first font of the list that has the character draws it, and only when none has it does the system's own fallback. There are two lists, each under its font in Settings > Appearance:

- **Fallback fonts**, under the terminal font, apply to everything set in the terminal font or the agent font: the terminal's output, the input and the agent's replies. They are kept in `zap-ng.toml` as `appearance.text.fallback_font_names`.
- **UI fallback fonts**, under the UI font, apply to the interface text: menus, tabs, settings and the like. They are kept in `zap-ng.toml` as `appearance.text.ui_fallback_font_names`.

Each list applies only to its own text, also when the terminal font and the UI font are the same font.

To use JetBrains Mono with Sarasa Gothic, for example, choose JetBrains Mono as the terminal font and add Sarasa Mono SC to its fallback fonts; to see Chinese in the interface in Sarasa Gothic too, add Sarasa Gothic SC to the UI fallback fonts. Fonts are added from the installed ones, moved up or down and removed; one that is not installed is marked so and skipped. Changes apply at once.

<a id="custom-themes"></a>

## Custom themes

A theme is a YAML file. Put it into the themes directory and restart ZapNG; the theme then appears in Settings > Appearance > Themes, on the ZapNG tab.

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
