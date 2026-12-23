# 快速上手

<p align="right">
    <a href="../getting-started.md">English</a> | <strong>中文</strong>
</p>

ZapNG 不需要账号，也不依赖云服务，你设置的东西都留在自己的电脑上。

1. **安装 ZapNG**。照[安装](installation.md)的说明安装并启动。第一个标签页运行你的登录 shell，支持 zsh、bash、fish 和 PowerShell，见 [Shell](terminal.md#shell)。
2. **授予权限（macOS）**。ZapNG 会请你打开完全磁盘访问权限等终端里的程序用得到的权限，之后在“设置 > 隐私 > 系统权限”里可以再看。
3. **接手已有的设置**。ZapNG 启动时如果找到 Zap 的安装，会询问是否导入，见[从 Zap 导入](importing-from-zap.md)。Warp 的设置见[从 Warp 迁移](migrate-from-warp.md)。
4. **给智能体配置模型**。打开设置，进入“提供商”，用“+ 添加提供商”或“快速添加”加一个模型提供商，见[智能体](agents.md)。
5. **添加你的主机**。SSH 主机保存为配置（profile），`~/.ssh/config` 里的主机一开始就列在里面，见 [SSH](ssh.md)。
6. **调成你喜欢的样子**。主题、字体和界面语言都在“设置 > 外观”里，见[设置](configuration.md)。

命令面板列出所有命令和它们的快捷键，“设置 > 快捷键”可以修改快捷键。
