# The terminal

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/terminal.md">中文</a>
</p>

<a id="shells"></a>

## Shells

ZapNG runs zsh, bash, fish and PowerShell with its shell integration: blocks, the input editor, completions. Settings > Features > Default shell for new sessions chooses the shell of new sessions, the system's default one or a program you name.

When your default shell is one ZapNG does not support, a banner says so and the session runs zsh instead. To use another supported shell, choose it in that setting.

Prompts set up by oh-my-zsh, Starship and Powerlevel10k work. The Pure prompt is not supported.

## The Tab key

Settings > Features > Tab key behavior chooses what Tab does in the input:

| Choice | Tab |
|--------|-----|
| Open completions menu | Completes the command; → accepts the autosuggestion |
| Accept autosuggestion | Accepts the autosuggestion; Ctrl-Space completes |
| Accept autosuggestion or complete | Takes the gray text; held down, opens the completions menu |

With Accept autosuggestion or complete, the gray text is the autosuggestion or, when there is none, the first completion; `+N` after it counts the other candidates. In a command:

- A short press takes the gray text and a space. A single candidate is taken at once; with none, Tab does nothing.
- Holding Tab for the long-press time (300 ms by default, set under the choice) opens the menu.
- With the cursor inside the command, Tab opens the menu.
- In the menu, Tab or Enter accepts the selected row, ↑ ↓ move the selection and Esc closes it. Shift-Tab does nothing.
- The shell's own completions are asked for when ZapNG has none, or as you type with Ask the shell for completions as you type.

In a message to the agent, Tab takes the autosuggestion, or else indents.

## Tabs

A tab's close button appears only while the pointer is on the tab, so a click meant for the tab can land on it. ZapNG asks before closing a tab whose button was clicked less than 250 ms after the pointer reached it.

Ask before closing a tab on a quick click, in Settings > Appearance > Tabs, turns the question off, as does the dialog's checkbox. `appearance.tabs.quick_close_threshold_ms` in `zap-ng.toml` sets the time.

## Image previews

Clicking a path to an image shows a thumbnail in the link's tooltip, also for a path on an SSH host.

<a id="notifications"></a>

## Notifications

ZapNG can send a desktop notification when something finishes or needs you while you are away from its window. Settings > Features > Notifications holds:

| Setting | Does |
|---------|------|
| Receive desktop notifications from ZapNG | Turns desktop notifications on or off |
| When a command takes longer than `<N>` seconds to complete | Notifies when a command that ran at least that long ends (30 seconds unless you change it), saying whether it succeeded |
| Notify when an agent completes a task | Notifies when an agent is done |
| Notify when a command or agent needs your attention to continue | Notifies when a command waits for input such as a password, or an agent waits for your answer |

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
