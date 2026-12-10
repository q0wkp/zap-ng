# 故障排查

<p align="right">
    <a href="./troubleshooting.md">English</a> | <strong>中文</strong>
</p>

如果这里的办法都不管用，请[提交 issue](https://github.com/q0wkp/zap-ng/issues/new/choose)并附上日志文件。

<a id="slow-shell-startup"></a>

## shell 启动很慢

ZapNG 要等 shell 执行完启动文件，才显示第一个提示符。等得久了，会有一条横幅说 shell 的启动时间似乎有点久，点“显示初始化命令块”可以看到启动文件到目前为止打印的内容。

- 在这些输出里找等待输入或等待网络的命令。
- 想自己找出是哪一行，可以先用空的启动文件启动 shell，看延迟是不是来自启动文件，再把其中的内容一半一半地放回去。
- 自己绘制提示符的提示符插件可能让 ZapNG 认不出提示符。oh-my-zsh、Starship 和 Powerlevel10k 都能用，Pure 提示符不受支持。

横幅“你的 shell 配置与 ZapNG 不兼容”也指向这里。shell 的启动文件把 shell 设置成 ZapNG 的集成无法配合的样子时，它就会出现。ZapNG 不会指出是哪一行，你可以用同样的办法自己找，把启动文件一半一半地放回去。

<a id="shell-exited"></a>

## shell 过早退出

横幅“Shell 进程过早退出！”表示 shell 在启动并做 Warpify 的过程中结束了。它下面的命令块显示 shell 和 ZapNG 的启动脚本打印的内容，通常能看出原因。

- 启动文件里有一行出错或者调用了 `exit`。请在别的终端里运行这个 shell，看到同样的错误后改正启动文件。
- 设置指向的位置没有安装这个 shell。请检查“设置 > 功能 > 新会话默认 shell”。

横幅里的“报告问题”会打开 ZapNG 的 issue 表单，请把命令块里的输出一并附上。

<a id="ssh-completions"></a>

## SSH 会话里补全失效

在没有使用 SSH 扩展的 SSH 会话里，补全等功能背后的命令由 ZapNG 通过会话自己的连接来执行，这条连接是借助 OpenSSH 的 ControlMaster 共享的。会话的输出里出现以 `channel <N>: open failed:` 开头的一行时，ZapNG 就认为这条共享连接出了问题，并显示一条横幅，说补全似乎不起作用，启用 SSH 扩展也许能解决。

`channel <N>: open failed` 是主机拒绝在一条连接上再开一个通道时 `ssh` 打印的信息。文档里写明的一个原因是主机 `sshd_config` 里的 `MaxSessions`，它限制一条网络连接上同时打开的会话数，而经 ControlMaster 复用的会话共用同一条这样的连接。

- 照横幅的建议为这台主机打开 SSH 扩展（“设置 > Warpify”），由它在主机上完成这些工作。见 [SSH 扩展](ssh.zh-CN.md#ssh-extension)。
- 如果主机是你自己的，而且 `open failed:` 后面的文字指向会话数限制，可以考虑调大它 `sshd_config` 里的 `MaxSessions`。

<a id="notifications"></a>

## 收不到通知

ZapNG 什么时候发通知，见[通知](terminal.zh-CN.md#notifications)。收不到时请逐项检查：

- “设置 > 功能”里的“接收来自 ZapNG 的桌面通知”是否打开，你期待的那一类通知是否打开。
- 只有你不在 ZapNG 的窗口前时才会发通知。
- 在 macOS 上，请在“系统设置 > 通知”里允许 ZapNG 发通知，并确认没有专注模式把它们静音。ZapNG 被拒绝权限时，会用横幅或弹出提示说明；在那里授予权限后可以测试一下：运行 `sleep <SECONDS>; true`，时间要超过你设的阈值，然后切到别的应用。
- 在 Linux 上，ZapNG 通过 D-Bus 把通知交给桌面的通知服务。没有这种服务的桌面（只有窗口管理器的环境）需要装一个通知守护进程，例如 dunst 或 mako。

<a id="xwayland"></a>

## 崩溃之后 ZapNG 在 Xwayland 下运行

在 Linux 上，ZapNG 在 Wayland 下启动时崩溃的话，下一次启动会改用 Xwayland，并用一条横幅说明。在 Xwayland 下，使用分数缩放时文字可能发虚。

想换回去，请在“设置 > 功能”里打开“使用 Wayland 进行窗口管理”，然后重启 ZapNG。如果再次崩溃，请附上日志文件提交 issue，在此期间继续使用 Xwayland。
