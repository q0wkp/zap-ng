# Getting started

<p align="right">
    <strong>English</strong> | <a href="./getting-started.zh-CN.md">中文</a>
</p>

ZapNG works without an account and without a cloud service: what you set up stays on your computer.

1. **Install ZapNG** as [Installation](installation.md) says, and start it. It opens a window with a tab running your login shell. zsh, bash, fish and PowerShell are supported; see [Shells](terminal.md#shells).
2. **Take over an earlier setup**, if you have one. When ZapNG finds a Zap install it asks whether to import it; see [Importing from Zap](importing-from-zap.md). For a Warp install, see [Migrating from Warp](migrate-from-warp.md).
3. **Give the agents a model.** The agents talk to the model providers you configure. Open the settings, go to Providers, and add a provider with + Add provider or from the Quick add catalog: its name, base URL, API key (empty for a local provider such as Ollama) and models. See [Agents](agents.md).
4. **Add your hosts.** Hosts you connect to over SSH are kept as profiles; the hosts of `~/.ssh/config` are listed from the start. See [SSH](ssh.md).
5. **Make it yours.** Themes, fonts and the interface language are in Settings > Appearance; see [Configuration](configuration.md).

The command palette lists every command with its key binding, and Settings > Keyboard shortcuts changes the bindings.
