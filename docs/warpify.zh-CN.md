# Warpify

<p align="right">
    <a href="./warpify.md">English</a> | <strong>中文</strong>
</p>

对一个 shell 做 Warpify，就是让它具备 ZapNG 的 shell 集成，也就是命令块、输入编辑器、补全和智能体。标签页一开始运行的那个 shell 从头就有这些。在它里面再启动的 shell（子 shell、另一台主机上的 shell）在 ZapNG 看来只是一个普通程序，做了 Warpify 之后才有。相关选项都在“设置 > Warpify”里。

<a id="subshells"></a>

## 子 shell

子 shell 是从标签页的 shell 里再启动的 shell，例如在提示符下输入 `bash` 或 `zsh`，或者运行 `docker exec -it <CONTAINER> bash`（`podman` 和 `run` 也一样）、`poetry shell`、`pipenv shell`，或者换用户的 `su`、`sudo -s`、`sudo -i`、`doas -s`。运行 bash、zsh 和 fish 的子 shell 可以做 Warpify，PowerShell 子 shell 不行。

ZapNG 认出一条会启动子 shell 的命令时，等子 shell 的提示符开始等待输入就对它做 Warpify，不询问；`sudo`、`su` 要密码时，输完密码后再做。有的 shell 不会表明自己在等待输入（版本低于 5.1 的 bash），这时 ZapNG 改为询问，按“Warpify 子 shell”（`ctrl-i`）即接受。在“设置 > Warpify”里关掉“子 shell 自动 Warpify”后，所有子 shell 都改为询问。会话做完 Warpify 后，会有一个命令块说明这一点。

| “设置 > Warpify”里的列表 | 内容 |
|--------------------------|------|
| 已添加的命令 | 会启动子 shell、希望 ZapNG 认出的命令，可以写正则表达式 |
| 拒绝列表中的命令 | 子 shell 既不自动 Warpify 也不询问的命令 |

在另一台主机上的子 shell 里，ZapNG 会在后台执行命令，用来提供补全、语法高亮等功能。

<a id="ssh"></a>

## SSH 会话

在“设置 > Warpify”里打开“对 SSH 会话启用 Warpify”后，交互式的 `ssh` 会话会被 Warpify。这时由装在主机上的一个程序，也就是 SSH 扩展，为 ZapNG 提供单靠 shell 拿不到的东西（文件、仓库状态、替智能体执行命令）。用的是哪个扩展、它怎样装到主机上，见 [SSH 扩展](ssh.zh-CN.md#ssh-extension)。

| “设置 > Warpify”里的设置 | 作用 |
|--------------------------|------|
| 对 SSH 会话启用 Warpify | 打开或关闭对 SSH 会话的 Warpify |
| 安装 SSH 扩展 | 主机上没有扩展时怎么办：始终询问、始终安装或从不安装 |
| 按主机记住的 SSH 扩展选择 | 记住了答案的主机；移除某台后会再次询问 |
| 拒绝列表中的主机 | 永远不做 Warpify 的主机，可以写正则表达式。在 ZapNG 的询问里选“不再 Warpify 此主机”，就会把主机加到这里 |
| 复用现有的 SSH ControlMaster | 接入你为这台主机配置好的、仍然存活的 ControlMaster，而不是另建一个 ZapNG 自己的；在新标签页里生效 |

通过 tmux 对 SSH 会话做 Warpify 的方式不可用，SSH 会话都通过 SSH 扩展来 Warpify。
