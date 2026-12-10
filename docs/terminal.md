# The terminal

<p align="right">
    <strong>English</strong> | <a href="./terminal.zh-CN.md">中文</a>
</p>

<a id="shells"></a>

## Shells

ZapNG runs zsh, bash, fish and PowerShell with its shell integration: blocks, the input editor, completions. Settings > Features > Default shell for new sessions chooses the shell of new sessions, the system's default one or a program you name.

When your default shell is one ZapNG does not support, a banner says so and the session runs zsh instead. To use another supported shell, choose it in that setting.

Prompts set up by oh-my-zsh, Starship and Powerlevel10k work. The Pure prompt is not supported.

## Tabs

a tab's close button shows only while the pointer is on the tab, so a click meant for the tab can land on it. When the button is clicked less than 250 ms after the pointer reached it, ZapNG asks before closing the tab. The question can be turned off in Settings > Appearance > Tabs or from the dialog itself, and the time is `appearance.tabs.quick_close_threshold_ms` in `zap-ng.toml`.

## Image previews

clicking a path to an image shows a thumbnail in the link's tooltip, also for a path on an SSH host.

<a id="notifications"></a>

## Notifications

ZapNG can send a desktop notification when something finishes or needs you while you are away from its window. Settings > Features > Notifications holds:

| Setting | Does |
|---------|------|
| Receive desktop notifications from ZapNG | Turns desktop notifications on or off |
| When a command takes longer than `<N>` seconds to complete | Notifies when a command that ran at least that long ends (30 seconds unless you change it), saying whether it succeeded |
| Notify when an agent completes a task | Notifies when an agent is done |
| Notify when a command or agent needs your attention to continue | Notifies when a command waits for input such as a password, or an agent waits for your answer |
| Play notification sounds | Plays a sound with a notification |
| Show in-app agent notifications | Shows agents' notifications inside ZapNG |
| Toast notifications stay visible for | How long a notification inside ZapNG stays on screen |

Commands an agent runs send no notification of their own.

Until you have chosen, ZapNG offers notifications in a banner the first time one would have been sent: Enable turns them on and asks the system for permission. On macOS, allow the system's request. If notifications do not arrive, see [Troubleshooting](troubleshooting.md#notifications).

<a id="launch-configurations"></a>

## Launch configurations

A launch configuration saves the windows, tabs and panes you have open, with their working directories, so that the same layout can be opened again.

| To | Do |
|----|----|
| Save the current layout | Run Save new launch configuration from the command palette, give it a name and save |
| Open a saved layout | Open the launch configuration palette, or the Launch Configurations entry of the app menu, and pick one |

Each configuration is a YAML file in the `launch_configurations` directory, `~/.zap-ng/launch_configurations/` on macOS and `${XDG_DATA_HOME:-~/.local/share}/zap-ng/launch_configurations/` on Linux. The file can be edited: a pane may carry commands to run when it opens.

```yaml
name: <Configuration name>
windows:
  - tabs:
      - title: <Tab title>
        layout:
          cwd: <DIRECTORY>
          commands:
            - exec: <COMMAND>
```

## Wayland

On Linux, Settings > Features > Use Wayland for window management chooses between Wayland and Xwayland; restart ZapNG for a change to take effect. Under Wayland the global hotkey is not available and window positions are not restored. [Troubleshooting](troubleshooting.md#xwayland) says what happens after a crash at start-up.
