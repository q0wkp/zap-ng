# Configuration

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/configuration.md">中文</a>
</p>

## The settings files

ZapNG keeps its settings in two files in one directory, `${XDG_CONFIG_HOME:-~/.config}/zap-ng` on Linux and `~/.zap-ng` on macOS:

| File | Holds |
|------|-------|
| `settings.toml` | The settings Warp also has, at the paths Warp's `settings.toml` uses |
| `zap-ng.toml` | The settings only ZapNG has (model providers, BYOP, CLI agents, the interface language and fonts, the proxy, SSH, sync, updates), the plugins' switches and settings, and the log limits |

A change to either file takes effect without a restart. Settings changes most of them too; a few, such as the log limits below, exist only in the file.

[Plugins](plugins.md#the-plugin-settings) says how to restore the factory settings.

## Interface language

The interface is available in English, Chinese, Japanese and Russian. It follows the system's language until you choose one in Settings > Appearance; some texts change at once, and all of them after a restart. A note under the setting says so until ZapNG has restarted, and a dialog says it once at the change; ticking Don't show again there turns the dialog off.

## Confirmations & tips

Settings > Confirmations & tips lists what ZapNG has stopped asking or showing after a ticked Don't show again, a dismissed banner or tip, or an Always allow:

| Group | Holds |
|-------|-------|
| Confirmations | Questions that were turned off: before quitting, before closing a tab on a quick click, before reconnecting or disconnecting an SSH session, those of the [Zap import](importing-from-zap.md), and the dialog after a language change |
| Permissions | What is allowed or blocked without asking: clipboard access for terminal programs, the AWS Bedrock login command, and in the agent's profiles reading files, writing to running commands and going on without asking questions |
| Per host | What to do about the SSH extension, and the CLI agent plugin hints dismissed, each host on a line of its own |
| Banners and tips | The banners and hints that were dismissed |

A restored question, banner or tip comes back on its next occasion, some only in a new session or after a restart.

Reset Tutorials opens the walkthrough of vertical tabs, the agent inbox and tab configs, and starts the resource center's tips over. The introductions of alias expansion, voice input and notifications, and the agent's offer to set up a repository, come back on their next occasion.

Three things are managed elsewhere: saved SSH passwords in the profile editor, accepted host keys in ssh's `known_hosts`, and an ignored suggestion by running its command again.

## Themes

Settings > Appearance > Themes lists the themes on two tabs, and its search finds themes on the tab shown.

| Tab | Holds |
|-----|-------|
| ZapNG | The built-in themes and your [custom themes](#custom-themes) |
| Tabby | The 193 terminal color schemes of the Tabby terminal, each made a full theme: the accent is the scheme's blue, and panels, menus and the active tab are shades of its background |

## Fallback fonts

A character a font lacks, such as a Chinese one, is drawn by the first font of a fallback list that has it. When none has it, the system's own fallback draws it.

Settings > Appearance has two lists, each under its font and each for its own text alone, also when both fonts are the same:

| List | Applies to | Path in `zap-ng.toml` |
|------|------------|-----------------------|
| Fallback fonts, under the terminal font | Text in the terminal font or the agent font: the terminal's output, the input, the agent's replies | `appearance.text.fallback_font_names` |
| UI fallback fonts, under the UI font | The interface text: menus, tabs, settings | `appearance.text.ui_fallback_font_names` |

To pair JetBrains Mono with Sarasa Gothic, for example, set the terminal font to JetBrains Mono and add Sarasa Mono SC to its fallback fonts. For Chinese in the interface, add Sarasa Gothic SC to the UI fallback fonts.

A listed font that is not installed is marked Not installed and skipped.

<a id="custom-themes"></a>

## Custom themes

A theme is a YAML file in the themes directory. It appears in Settings > Appearance > Themes, on the ZapNG tab.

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

The colors above are only an example. `details` is `darker` for a dark theme and `lighter` for a light one. The [`themes/`](../themes) directory of the repository holds complete themes to start from.

## Proxy

Settings > Network chooses the proxy for everything ZapNG sends over the network:

| Mode | Proxy |
|------|-------|
| System, the default | The one in the environment variables `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY`; on macOS, if they name none, the one in the system settings, with its list of bypassed hosts and domains unless `NO_PROXY` is set |
| Custom | An HTTP, HTTPS or SOCKS proxy at the URL you enter, except for the hosts on the no-proxy list |
| Off | None, whatever the environment says |

Requests to this machine never go through a proxy. A change applies to every request made after it; one under way, such as the event stream of an MCP server, keeps its proxy until it ends.

`git` and `gh`, which ZapNG runs for its Git buttons, follow the setting too, except that an `http.proxy` in your Git configuration comes first.

A new terminal on this machine gets the proxy in the variables `http_proxy`, `https_proxy`, `all_proxy` and `no_proxy`, for the programs you run there, such as `curl`, `git` and Claude Code:

- If the environment ZapNG was started in names a proxy, the terminal keeps it, and nothing is added. What your shell's start-up files export replaces these variables.
- The username and password of the proxy are part of these variables. Every program in the terminal can read them, so they may leak.
- A terminal that is already open keeps its variables. Remote hosts and containers get none.

On macOS, Exclude simple hostnames in the system settings holds for ZapNG's own requests alone. `git`, `gh` and the programs in a terminal use the proxy for such hosts, because the variables cannot express it.

MCP servers started by a command use their own settings, and so does SSH, whose proxy is part of the [profile](ssh.md).

## Log files

The log file is rotated when it reaches 50 MB, also while ZapNG runs. The oldest log files are deleted to keep all of them within 500 MB.

`zap-ng.toml` sets both limits, in megabytes. `0` turns a limit off, and a change takes effect at the next start:

```toml
[logging]
max_file_size_mb = 50
max_total_size_mb = 500
```
