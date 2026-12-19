# 终端

<p align="right">
    <a href="../terminal.md">English</a> | <strong>中文</strong>
</p>

<a id="shells"></a>

## Shell

ZapNG 运行 zsh、bash、fish 和 PowerShell 时带有它的 shell 集成，也就是命令块、输入编辑器和补全。“设置 > 功能 > 新会话默认 shell”决定新会话用哪个 shell，可以是系统默认的，也可以是你指定的程序。

你的默认 shell 不受 ZapNG 支持时，会有一条横幅说明这一点，会话改用 zsh。想用另一个受支持的 shell，就在上面那项设置里选它。

oh-my-zsh、Starship 和 Powerlevel10k 设置的提示符都能用。Pure 提示符不受支持。

## Tab 键

“设置 > 功能 > Tab 键行为”决定 Tab 在输入框里做什么：

| 选项 | Tab |
|------|-----|
| 打开补全菜单 | 补全命令；→ 接受自动建议 |
| 接受自动建议 | 接受自动建议；Ctrl-Space 补全 |
| 接受自动建议或补全 | 接受灰色文字；按住时打开补全菜单 |

选“接受自动建议或补全”时，灰色文字是自动建议，没有自动建议时是第一个补全，后面的 `+N` 是其余候选的个数。在命令里：

- 短按 Tab 填入灰色文字，后面加一个空格。只有一个候选时按下就填入，没有候选时什么也不做。
- 按住 Tab 超过长按时间（默认 300 毫秒，在这个选项下面设置）会打开菜单。
- 光标在命令中间时，Tab 打开菜单。
- 在菜单里，Tab 或 Enter 填入选中的一项，↑ ↓ 移动选择，Esc 关闭菜单。Shift-Tab 不做任何事。
- ZapNG 没有补全时会问 Shell 要补全；打开“输入时获取 Shell 补全”后，输入时也会问。

在给 agent 的消息里，Tab 接受自动建议，没有自动建议时缩进。

## 标签页

标签页的关闭按钮只在鼠标指针停在标签页上时才显示，所以本想点标签页的一次点击可能落在它上面。指针移到按钮上不到 250 ms 就点下去时，ZapNG 会先询问再关闭标签页。

关掉“设置 > 外观 > 标签页”里的“快速点击关闭按钮时先确认”，或者勾选对话框里的复选框，以后就不询问了。这个时间由 `zap-ng.toml` 里的 `appearance.tabs.quick_close_threshold_ms` 设置。

## 图片预览

点击指向图片的路径，链接提示框里会显示缩略图，SSH 主机上的路径也可以。

<a id="notifications"></a>

## 通知

你不在 ZapNG 的窗口前时，某件事做完了或者需要你处理，ZapNG 可以发一条桌面通知。“设置 > 功能 > 通知”里有这些设置：

| 设置 | 作用 |
|------|------|
| 接收来自 ZapNG 的桌面通知 | 打开或关闭桌面通知 |
| 当命令执行时间超过 `<N>` 秒时完成 | 运行了至少这么久的命令结束时通知（不改的话是 30 秒），并说明它是否成功 |
| 智能体完成任务时通知 | 智能体做完时通知 |
| 命令或智能体需要继续操作时通知 | 命令在等待输入（例如密码），或者智能体在等你回答时通知 |

智能体执行的命令本身不发通知。

在你做出选择之前，第一次本该发通知的时候，ZapNG 会用一条横幅询问是否启用通知。点“启用”就会打开通知，并向系统申请权限；在 macOS 上请允许系统的这个请求。收不到通知时见[故障排查](troubleshooting.md#notifications)。

<a id="launch-configurations"></a>

## 启动配置

启动配置保存你当前打开的窗口、标签页和窗格，连同它们的工作目录，以后可以原样打开同一套布局。

| 要做的事 | 做法 |
|----------|------|
| 保存当前布局 | 在命令面板里运行“保存新启动配置”，起个名字后保存 |
| 打开保存过的布局 | 打开“启动配置面板”，或者应用菜单里的“启动配置”，从中选一个 |

每个启动配置是 `launch_configurations` 目录里的一个 YAML 文件，这个目录在 macOS 上是 `~/.zap-ng/launch_configurations/`，在 Linux 上是 `${XDG_DATA_HOME:-~/.local/share}/zap-ng/launch_configurations/`。文件可以手动编辑，窗格可以带上打开时要执行的命令。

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

在 Linux 上，“设置 > 功能 > 使用 Wayland 进行窗口管理”在 Wayland 和 Xwayland 之间选择，改动在重启 ZapNG 后生效。在 Wayland 下全局快捷键不可用，窗口位置也不会恢复。启动时崩溃之后会发生什么，见[故障排查](troubleshooting.md#xwayland)。
