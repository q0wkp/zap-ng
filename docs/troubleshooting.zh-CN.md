# 故障排查

<p align="right">
    <a href="./troubleshooting.md">English</a> | <strong>中文</strong>
</p>

如果这里的办法都不管用，请[提交 issue](https://github.com/q0wkp/zap-ng/issues/new/choose)并附上日志。在命令面板里运行“查看 ZapNG 日志”，会把日志打包成一个 zip 文件。日志文件本身在 macOS 上是 `~/Library/Logs/zap-ng.log`，在 Linux 上是 `~/.local/state/zap-ng/zap-ng.log`。

<a id="slow-shell-startup"></a>

## shell 启动很慢

ZapNG 要等 shell 执行完启动文件，才显示第一个提示符。等得久了会出现一条横幅，点其中的“显示初始化命令块”可以看到启动文件到目前为止打印的内容。

- 在这些输出里找等待输入或等待网络的命令。
- 找不到的话，先用空的启动文件启动 shell，延迟消失后再把文件里的内容一半一半地放回去。

横幅“你的 shell 配置与 ZapNG 不兼容”也会链接到这里。这说明启动文件里有一行把 shell 设置成了 ZapNG 无法配合的样子，用同样一半一半放回的办法就能找到它。

在“编辑提示词”里选了“Shell 提示符（PS1）”时，oh-my-zsh、Starship 和 Powerlevel10k 的提示符都能用。Pure 提示符不受支持，过旧的 Powerlevel10k 需要[更新](https://github.com/romkatv/powerlevel10k#how-do-i-update-powerlevel10k)，遇到这两种情况都会有横幅提示。

<a id="shell-exited"></a>

## shell 过早退出

| 横幅 | 含义 | 下方显示 |
|------|------|----------|
| Shell 进程过早退出！ | shell 在启动并做 Warpify 的过程中结束了 | shell 和 ZapNG 的启动脚本打印的内容 |
| Shell 进程无法启动！ | shell 的进程根本没能启动 | 错误信息，点“复制错误”可以复制 |

显示的内容通常能看出原因：

- 启动文件里有一行出错或者调用了 `exit`。请在别的终端里运行这个 shell，看到同样的错误后改正启动文件。
- 设置指向的位置没有安装这个 shell。请检查“设置 > 功能 > 新会话默认 shell”。

横幅里的“报告问题”会打开 ZapNG 的 issue 表单，请把横幅显示的内容一并附上。

<a id="ssh-completions"></a>

## SSH 会话里补全失效

没有使用 SSH 扩展时，ZapNG 通过会话自己的连接执行补全背后的命令，这条连接借助 OpenSSH 的 ControlMaster 共享。会话的输出里出现以 `channel <N>: open failed:` 开头的一行时，会有一条横幅说补全似乎没有正常工作。

主机拒绝在这条连接上再开一个通道时，`ssh` 就会打印这一行。一个原因是主机 `sshd_config` 里的 `MaxSessions`，它限制一条网络连接上同时打开的会话数。

- 在这台主机上使用 SSH 扩展，由它在主机上完成这些工作。对应的设置是“设置 > Warpify”里的“安装 SSH 扩展”，见 [SSH 扩展](ssh.zh-CN.md#ssh-extension)。
- 如果主机是你自己的，而且 `open failed:` 后面的文字指向会话数限制，就调大它 `sshd_config` 里的 `MaxSessions`。

<a id="notifications"></a>

## 收不到通知

ZapNG 什么时候发通知，见[通知](terminal.zh-CN.md#notifications)。收不到时请逐项检查：

- “设置 > 功能”里的“接收来自 ZapNG 的桌面通知”是否打开，你期待的那一类通知是否打开。
- 只有你不在 ZapNG 的窗口前时才会发通知。
- 在 macOS 上，请在“系统设置 > 通知”里允许 ZapNG 发通知，并确认没有专注模式把它们静音。ZapNG 被拒绝权限时会用横幅或弹出提示说明。
- 在 Linux 上，ZapNG 通过 D-Bus 把通知交给桌面的通知服务。只有窗口管理器的环境需要装一个通知守护进程，例如 dunst 或 mako。

想测试一下，可以运行 `sleep <SECONDS>; true`，时间要超过你设的阈值，然后切到别的应用。

<a id="xwayland"></a>

## 崩溃之后 ZapNG 在 Xwayland 下运行

在 Linux 上，ZapNG 在 Wayland 下启动时崩溃的话，下一次启动会改用 Xwayland，并用一条横幅说明。在 Xwayland 下，使用分数缩放时文字可能发虚。

想换回去，请在“设置 > 功能”里打开“使用 Wayland 进行窗口管理”，然后重启 ZapNG。如果再次崩溃，请附上日志提交 issue，在此期间继续使用 Xwayland。
