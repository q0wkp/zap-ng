# 从 Zap 导入

<p align="right">
    <a href="../importing-from-zap.md">English</a> | <strong>中文</strong>
</p>

启动时，ZapNG 会查找 Zap 的安装，找到后询问是否导入。点“导入并重新启动”就开始导入，点“下次再说”则下次启动时再问，勾选“不再显示”会关掉这个询问。

想随时发起询问，可以在“设置 > 插件”里点插件“Zap 升级助手”下面的“导入…”。

导入会替换 ZapNG 已有的设置和数据，所以请在还没用过的 ZapNG 里导入。

## 导入哪些内容

| Zap 的内容 | 导入到哪里 |
|------------|------------|
| 设置 | ZapNG 的 `settings.toml`，只有 ZapNG 才有的设置放进 `zap-ng.toml` |
| 文件、历史记录和数据 | ZapNG 的目录，见下表 |
| 系统钥匙串里的密钥，包括 SSH 管理器里各服务器的密码 | ZapNG 在钥匙串里的条目 |

| Zap 的目录 | ZapNG 的目录 |
|------------|--------------|
| `~/.zap` | `~/.zap-ng` |
| `~/.config/zap`（Linux） | `~/.config/zap-ng` |
| `~/.local/share/zap`（Linux） | `~/.local/share/zap-ng` |
| `~/.local/state/zap`（Linux） | `~/.local/state/zap-ng` |
| `~/Library/Application Support/dev.zap.Zap`（macOS） | `~/Library/Application Support/dev.q0wkp.zapng` |

在 macOS 上，Zap 保存在系统偏好设置里的那部分设置不会被导入。

Zap 自己的文件既不会被改动，也不会被删除。导入完成后，ZapNG 会给出删除 Zap 各目录的 `rm -rf` 命令，由你自己执行。

## Zap 的云同步

Zap 把数据同步到描述为 `ZAP_CONFIG` 的 gist，而 ZapNG 找的是描述为 `ZAP_NG_CONFIG` 的 gist。所以 Zap 配置过云同步时，询问里会给出三种导入方式：

| 按钮 | 这个 gist 怎么处理 |
|------|--------------------|
| 导入，并复制一份同步的 gist | 复制一份给 ZapNG 用，Zap 的同步照常可用 |
| 导入，并把同步的 gist 改名 | 这个 gist 归 ZapNG 使用，Zap 将找不到它 |
| 导入，但不导入同步 | 它仍归 Zap 使用，同步的令牌不会被导入 |

在点击这三种方式之一前勾选“不再显示”，ZapNG 就会记住这一选择，之后的导入直接沿用，不再询问。该选择保存在 `zap-ng.toml` 的 `zap_import.synced_gist` 中（`ask`、`copy`、`rename` 或 `leave`）。

## 再次导入 Zap 的设置

导入之后，如果 Zap 的 `settings.toml` 又有改动，ZapNG 会在启动时询问是否再次导入 Zap 的设置。

点“导入设置并重新启动”，ZapNG 的 `settings.toml` 会被 Zap 的替换，其他内容不会被复制。点“跳过这次变化”，要等 Zap 的设置下次改动时才会再问。

## 关掉询问

两种询问在“设置 > 插件”里这个插件的下面各有一个开关，在询问里勾选“不再显示”就是关掉对应的开关。关闭插件本身，两种询问和导入就都没有了；它仍会在启动时转换旧版 ZapNG 的配置。

| 开关 | 对应的询问 |
|------|------------|
| 启动时询问是否导入 Zap | 是否导入 Zap 的安装 |
| 启动时询问是否再次导入 Zap 的设置 | 是否导入 Zap 改动过的设置 |
