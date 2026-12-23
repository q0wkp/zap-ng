# Getting started

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/getting-started.md">中文</a>
</p>

ZapNG works without an account and without a cloud service: what you set up stays on your computer.

1. **Install ZapNG** as [Installation](installation.md) says, and start it. The first tab runs your login shell: zsh, bash, fish or PowerShell; see [Shells](terminal.md#shells).
2. **Grant permissions (macOS).** ZapNG asks for Full Disk Access and the other permissions programs in the terminal need; Settings > Privacy > System permissions shows them again.
3. **Take over an earlier setup.** When it starts, ZapNG asks whether to import a Zap install it finds; see [Importing from Zap](importing-from-zap.md). For Warp, see [Migrating from Warp](migrate-from-warp.md).
4. **Give the agents a model.** In the settings, go to Providers and add a model provider with + Add provider or from Quick add; see [Agents](agents.md).
5. **Add your hosts.** SSH hosts are kept as profiles, and the hosts of `~/.ssh/config` are listed from the start; see [SSH](ssh.md).
6. **Make it yours.** Themes, fonts and the interface language are in Settings > Appearance; see [Configuration](configuration.md).

The command palette lists every command with its key binding, and Settings > Keyboard shortcuts changes the bindings.
