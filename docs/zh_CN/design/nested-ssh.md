# 在 SSH 会话中发起 SSH

<p align="right">
    <a href="../../design/nested-ssh.md">English</a> | <strong>中文</strong>
</p>

本页介绍在 SSH 会话中（local > bastion > staging）输入 `ssh` 时，所连接的主机如何获得 SSH 扩展，供处理这部分代码的开发者参考。SSH 会话的使用方法见 [SSH](../ssh.md)。

## 第一跳完成的工作及后续跳缺少的内容

在本地 shell 中输入 `ssh` 时，shell 集成中的 `ssh` 包装器会将该连接作为 ControlMaster 启动，并让套接字位于本机。ZapNG 随后在该主机上执行的所有操作，都是通过这个套接字、由本机发起的第二次 `ssh` 来完成的，包括检测平台、检查并安装扩展、启动扩展的代理、运行该会话的后台命令，以及最后停止主控。

在堡垒机的 shell 中输入 `ssh` 时，该命令会使用堡垒机自身的 OpenSSH、`~/.ssh/config`、DNS 和凭据，在堡垒机上运行。它的 ControlMaster 套接字位于堡垒机上，本机启动的任何 `ssh` 都无法使用它。因此，在后续跳中，前面提到的那些第二次 `ssh` 命令都会改为在堡垒机上运行，由堡垒机的 SSH 扩展启动，其输入和输出则通过 ZapNG 与该扩展已有的连接传输。这条字节流就是一条隧道。

这一过程不使用用户的终端，也不会在任何主机上开放端口。

## 组成部分

| 部分 | 位置 | 作用 |
|---|---|---|
| 主机上 shell 中的 `ssh` 包装器 | `app/assets/bundled/bootstrap/bash_body.sh`、`zsh_body.sh` | 在该主机上把输入的 `ssh` 作为 ControlMaster 运行，并将该套接字告知 ZapNG |
| 前导部分 | `app/src/terminal/writeable_pty/nested_ssh.rs` | 使用本地 shell 环境中的设置，在主机上的 shell 中启用包装器 |
| 扩展侧的隧道 | `app/src/remote_server/tunnels.rs`（`Tunnels`） | 通过其所在主机上的套接字运行 `ssh`，并承载该命令的三条流 |
| ZapNG 侧的隧道 | `crates/remote_server/src/client/tunnel.rs`（`Tunnel`） | 把一条此类命令的三条流分别作为读取器、写入器和进程 |
| 路由与跳 | `crates/remote_server/src/nested.rs` | 为主机上的套接字命名，找到能够到达该套接字的扩展，并记录每一跳的路径和状态 |
| 会话控制器 | `app/src/terminal/writeable_pty/remote_server_controller.rs` | 接受一跳，把父级的连接交给它，并在父级重连后重新连接它 |

## 一跳如何获得扩展

1. 当 ZapNG 将 shell 集成写入主机上的 bash 或 zsh 时，会先写入一行内容，设置 `ZAP_NG_NESTED_SSH=1`、`WARP_USE_SSH_WRAPPER=1`、`SSH_SOCKET_DIR="$HOME/.ssh"` 以及包装器的各项设置（保活、连接超时、复用 ControlMaster、Warpify 拒绝列表）。仅当为该 shell 提供服务的扩展报告了 `tunnel` 能力，且 SSH Warpification 已开启时，ZapNG 才会这样做。
2. 用户输入 `ssh staging`。包装器会像在本地一样运行该命令。它会在堡垒机的 `~/.ssh/<session number>` 上启动一个 ControlMaster（如果启用了复用，则使用用户自己的主控），探测登录 shell，然后运行交互式 `ssh`，由后者发送 SSH hook。
3. 在 hook 中，包装器会把套接字命名为 `/zap-ng-nested/<session number of the bastion's shell><path of the socket on the bastion>`。本机上不存在这样的路径，因此它不会被当作本地套接字。
4. 当路径中点名的会话是同一窗格内新会话周围的会话之一，且为该会话提供服务的扩展具备隧道能力时，控制器会接受并记录这一跳，然后把该会话的连接作为路由交给这一跳。
5. 从这里开始，第一跳的代码原样运行。凡是要用套接字路径启动 `ssh` 的地方，都会查询该路径（`nested::route_for`）。如果套接字位于主机上，这条命令就改为通过隧道执行。平台仍会被检测，安装模式以及为该主机记住的应答仍然适用，提示也相同，扩展仍由同一个脚本安装，本机上传这一回退方式也保持不变（通过隧道送入 `cat`，代替 `scp`）。
6. 新主机扩展的代理同样通过隧道启动，其标准输入和输出就是这条连接。

同一用户在堡垒机上启动的 shell（`bash`、`zsh`、zmx 会话的 shell）共享堡垒机会话的连接，因此在该 shell 中输入的 `ssh` 同样是通过这条连接的一跳。其他用户的 shell（`su`、`sudo -s`）拥有自己的扩展，该扩展以该用户的身份运行，能够访问该用户的套接字。

## 隧道

请求一条隧道时，需要给出扩展所在主机上的套接字路径、用途和命令。扩展会运行以下命令：

```
ssh -o BatchMode=yes -o ControlMaster=no -o ForwardAgent=no -o ClearAllForwardings=yes \
    -q -o PasswordAuthentication=no -o ForwardX11=no -o ControlPath=<socket> placeholder@placeholder <command>
```

或者，当用途为停止主控时，使用同样的命令并加上 `-O exit`，且不带命令。

- 目标中不指定任何主机，`BatchMode` 又会禁止所有提示，因此套接字后面没有活跃的主控时，命令就会失败。隧道只能接入用户自己的 `ssh` 建立并完成认证的连接。
- 套接字路径必须是绝对路径，且不能包含控制字符，以免被解析为选项。
- 输入、输出和错误输出各有 256 KiB 的窗口（`WINDOW`），并以不超过 32 KiB 的分片传输（`MAX_CHUNK`）。任一侧只发送对方尚有空间接收的数据。读取方的缓冲区中被取走 64 KiB 后，它会再授予更多窗口；扩展则会在输入写入命令的过程中归还输入窗口。
- 客户端发送的数据超出其输入窗口时，就会失去这条隧道。
- 隧道归属于打开它的连接。该连接关闭时，该连接上各条隧道所运行的命令也会停止。
- 命令结束时，扩展会报告其退出码。如果隧道自身的连接丢失，它就会以退出码 255 结束，这也是 OpenSSH 在连接丢失时给出的退出码，因此为本地 `ssh` 编写的代码也会以同样的方式读取这个退出码。

## 协议与较早版本的扩展

这些消息是对远程服务器协议的补充，和 ZapNG 的其他新增内容一样从 1000 开始编号：

| 消息 | 所属类型 | 编号 |
|---|---|---|
| `OpenTunnel` | `SessionScopedRequest` | 1010 |
| `TunnelInput`、`TunnelWindow`、`CloseTunnel` | `Notification` | 1000、1001、1002 |
| `OpenTunnelResponse`、`TunnelOutput`、`TunnelWindow`、`TunnelClosed` | `ServerMessage` | 1006、1007、1008、1009 |
| `capabilities` | `InitializeResponse` | 1000 |

扩展会在握手应答中说明它在基础协议之外还能做什么。这个扩展指明了 `tunnel`。较早版本的 ZapNG SSH Extension 和 Warp SSH Extension 不会指明任何内容。因此 ZapNG 不会发送任何隧道消息，也不会在该主机的 shell 中启用包装器，在该主机上输入的 `ssh` 就是普通的 SSH。

## 跳的状态

| 状态 | 扩展控件 | 会发生什么 |
|---|---|---|
| 已由扩展提供服务 | 扩展的控件，与第一跳相同 | 文件、命令和 Agent 的上下文都来自新主机 |
| 无扩展 | 无 | 当主机的应答是继续而不使用扩展、安装失败或父级没有隧道时，会话就是普通 SSH 会话 |
| 等待父级 | “等待 <host>” | 父级与其扩展的连接已丢失，该跳的隧道也随之丢失 |

一跳的 SSH 控件会显示沿途的主机和最后一站的登录账号，即 `bastion > dev@staging`。

- 执行 `exit` 后，会关闭该跳的连接，并通过隧道停止其主控。堡垒机的会话从未发生改变，因此提示符重新由堡垒机的扩展提供。
- 父级的连接丢失时，它后面的每一跳都会以退出码 255 结束，并被标记为等待状态。父级重新连接后，那些等待它的跳会通过新隧道重新连接，每一跳也会对其后面的跳做同样的事。整条链会从第一台主机开始向外恢复连接。
- 只有当该跳在终端中的 SSH 会话仍然存活时，才会重新连接它。第一跳的网络连接丢失时，终端中的 `ssh` 会结束，所有跳也会随之结束；标签页重连会重新启动第一跳，但不会重新键入后续的 `ssh` 命令。

## 安全

- 私钥留在原处。在堡垒机上输入的 `ssh` 会用堡垒机已有的凭据完成认证。
- Agent 转发从不开启。输入的 `ssh` 会获得用户提供的选项，而隧道的 `ssh` 会被传入 `ForwardAgent=no`。
- 主机密钥发生变化后，输入的 `ssh` 会像往常一样拒绝它。ZapNG 新增的任何内容都不会改动主机密钥检查，隧道的 `ssh` 也不会自行建立连接。
- 保存在 ZapNG 中的密码，是对本机启动的 `ssh` 所给出提示的回答。主机上的 `ssh` 会在终端中询问。
- shell 不能指定其他窗格的连接，因为套接字名称中的会话必须位于新会话周围。
- 过程中出现任何失败（没有套接字目录、隧道被拒绝、安装失败），最终都仍是普通 SSH 会话。
