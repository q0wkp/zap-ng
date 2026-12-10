# 快速上手

<p align="right">
    <a href="./getting-started.md">English</a> | <strong>中文</strong>
</p>

ZapNG 不需要账号，也不依赖云服务，你设置的东西都留在自己的电脑上。

1. **安装 ZapNG**。照[安装](installation.zh-CN.md)的说明安装并启动。它会打开一个窗口，里面的标签页运行你的登录 shell。支持 zsh、bash、fish 和 PowerShell，见 [Shell](terminal.zh-CN.md#shells)。
2. **接手已有的设置**（如果有）。ZapNG 找到 Zap 的安装时会询问是否导入，见[从 Zap 导入](importing-from-zap.zh-CN.md)。Warp 的安装见[从 Warp 迁移](migrate-from-warp.zh-CN.md)。
3. **给智能体配置模型**。智能体使用你配置的模型提供商。打开设置，进入“提供商”，用“+ 添加提供商”或“快速添加”里的目录加一个提供商，填上名称、Base URL、API Key（Ollama 这样的本地提供商留空）和模型。见[智能体](agents.zh-CN.md)。
4. **添加你的主机**。通过 SSH 连接的主机保存为配置（profile），`~/.ssh/config` 里的主机一开始就列在里面。见 [SSH](ssh.zh-CN.md)。
5. **调成你喜欢的样子**。主题、字体和界面语言都在“设置 > 外观”里，见[设置](configuration.zh-CN.md)。

命令面板列出所有命令和它们的快捷键，“设置 > 快捷键”可以修改快捷键。
