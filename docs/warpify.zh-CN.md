# Warpify

<p align="right">
    <a href="./warpify.md">English</a> | <strong>中文</strong>
</p>

对一个 shell 做 Warpify，就是让它具备 ZapNG 的 shell 集成，也就是命令块、输入编辑器、补全和智能体。标签页一开始运行的那个 shell 从头就有这些。

在它里面再启动的 shell（子 shell、另一台主机上的 shell）在 ZapNG 看来只是一个普通程序，做了 Warpify 之后才有。相关选项都在“设置 > Warpify”里。

<a id="subshells"></a>

## 子 shell

子 shell 是从标签页的 shell 里再启动的 shell。运行 bash、zsh 和 fish 的子 shell 可以做 Warpify，ZapNG 认得下面这些启动子 shell 的命令：

| 子 shell | 命令 |
|----------|------|
| 直接启动的 shell | `bash`、`zsh`、`fish`，带路径也可以 |
| 容器里的 | `docker exec -it <CONTAINER> bash`、`docker run`，换成 `podman` 也一样 |
| 某个环境的 | `poetry shell`、`pipenv shell`、`aws-vault exec`、`flox activate` |
| 换了用户的 | `su`、`sudo -s`、`sudo -i`、`sudo bash`、`doas -s` |

运行这样的命令后，ZapNG 等子 shell 的提示符开始等待输入，就对它做 Warpify；`sudo`、`su` 要密码时，输完密码后再做。在这之前 ZapNG 会询问，按“Warpify 子 shell”（`ctrl-i`）即接受。

下面几种情况 ZapNG 只询问，不会自己做 Warpify：

- 在“设置 > Warpify”里关掉了“子 shell 自动 Warpify”；
- 版本低于 5.1 的 bash 在容器里、别的主机上，或者在给它另开终端的 `sudo` 下面运行，这时它不会表明自己在等待输入；
- 命令只是与 `ssh` 类似，包括 `gcloud compute ssh`、`eb ssh`、`doctl compute ssh`。

| “设置 > Warpify”里的列表 | 内容 |
|--------------------------|------|
| 已添加的命令 | 另外一些会启动子 shell 的命令，与上面的命令同样对待，可以写正则表达式 |
| 拒绝列表中的命令 | 子 shell 既不自动 Warpify 也不询问的命令，可以写正则表达式 |

<a id="ssh"></a>

## SSH 会话

在“设置 > Warpify”里打开“对 SSH 会话启用 Warpify”后，交互式的 `ssh` 会话会被 Warpify。这一项默认是打开的。
同一页“拒绝列表中的主机”里的主机用普通的 `ssh` 连接，不会被 Warpify。每一项是一个正则表达式，与输入的主机名和 SSH 配置解析出的主机名匹配。这个列表在新开的标签页里生效。

这时装在主机上的 SSH 扩展为 ZapNG 提供单靠 shell 拿不到的东西（文件、仓库状态、替智能体执行命令）。用的是哪个扩展、它怎样装到主机上，见 [SSH 扩展](ssh.zh-CN.md#ssh-extension)。

| “设置 > Warpify”里的设置 | 作用 |
|--------------------------|------|
| 对 SSH 会话启用 Warpify | 打开或关闭对 SSH 会话的 Warpify |
| 安装 SSH 扩展 | 主机上没有扩展时怎么办：始终询问（默认）、始终安装或从不安装 |
| 按主机记住的 SSH 扩展选择 | 记住了答案的主机；移除某台后会再次询问 |
| 复用现有的 SSH ControlMaster | 接入你为这台主机配置好的、仍然存活的 ControlMaster，而不是另建一个 ZapNG 自己的；在新标签页里生效 |
