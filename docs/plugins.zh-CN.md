# 插件

<p align="right">
    <a href="./plugins.md">English</a> | <strong>中文</strong>
</p>

ZapNG 的插件是在沙箱里运行的 WebAssembly 组件。

## 编写插件

插件是一个目录，里面有清单 `plugin.toml` 和一个按 [`crates/zap_ng_plugin/wit/plugin.wit`](../crates/zap_ng_plugin/wit/plugin.wit) 中的接口构建的 WebAssembly 组件。ZapNG 加载随它附带的插件和 `~/.zap-ng/plugins` 里的插件，并在清单列出的钩子上调用它们。

```toml
id = "example"
name = "Example"
version = "0.1.0"
api = "0.1"
wasm = "example.wasm"
hooks = ["<hook>"]

[[actions]]
hook = "<hook>"
title = "<按钮文字>"
description = "<按钮的作用>"

[[settings]]
key = "<setting>"
default = true
title = "<开关的名称>"
description = "<开关打开后的作用>"
```

- `name`、`description` 以及功能（action）和设置项（setting）的 `title` 和 `description` 可以是一段文字，也可以是每种语言一段文字的表，例如 `name = { en = "Example", zh-CN = "示例" }`；ZapNG 显示界面语言对应的那一段，没有就显示英文的。
- 一个设置项就是插件设置里的一个开关。它的状态保存为插件配置里的 `<setting>`，插件用宿主的 `plugin-config` 读取；没有设置过时取 `default`。
- 一个功能就是插件设置里的一个按钮：点击后以空的 payload 在 `hook`（须是 `hooks` 中的一个）上调用插件，并显示插件的回答。

- 插件在沙箱里运行：它只能看到自己的工作目录和宿主接口提供的函数。
- 工作目录之外的目录和系统钥匙串，只开放给随 ZapNG 附带的插件。
- 插件可以提供一个供其他插件依赖的名字（`provides = ["runtime:<name>"]`、`requires = ["runtime:<name>"]`），例如某种语言的运行时，并先于依赖它的插件加载。

<a id="the-plugin-settings"></a>

## 插件设置

“设置 > 插件”列出找到的插件，每个插件有一个启用或停用它的开关、它的各个设置项的开关和它的功能按钮，未加载的插件会注明原因。开关的状态和插件的配置保存在 `zap-ng.toml` 里：

```toml
[plugins.<id>]
enabled = false

[plugins.<id>.config]
<key> = "<value>"
```

同一页面还可以恢复出厂设置：确认后，ZapNG 删除它在这台电脑上保存的全部内容（设置、主题、历史记录、会话、保存在系统钥匙串里的密钥，以及 `~/.zap-ng/plugins` 里的插件），保留日志文件，然后像全新安装一样重新启动。

## 构建随附的插件

[`plugins/`](../plugins) 里的插件用 `script/build_plugins <DEST>` 构建，需要 Rust 的 `wasm32-wasip2` 目标。
