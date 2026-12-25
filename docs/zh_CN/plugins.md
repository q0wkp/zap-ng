# 插件

<p align="right">
    <a href="../plugins.md">English</a> | <strong>中文</strong>
</p>

ZapNG 的插件是在沙箱里运行的 WebAssembly 组件。安装插件时，把它的目录放进 `~/.zap-ng/plugins` 即可。

## 编写插件

插件是一个目录，里面有清单 `plugin.toml` 和一个按 [`crates/zap_ng_plugin/wit/plugin.wit`](../../crates/zap_ng_plugin/wit/plugin.wit) 中的接口构建的 WebAssembly 组件。用 Rust 写时，它是一个 `cdylib` crate，用 `wit-bindgen` 生成绑定，构建命令如下：

```sh
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2
```

```toml
id = "example"
name = "Example"
version = "0.1.0"
api = "0.1"
wasm = "example.wasm"
hooks = ["<hook>"]

[[actions]]
hook = "<hook>"
title = "<Button text>"
description = "<What the button does>"

[[settings]]
key = "<setting>"
default = true
title = "<Switch label>"
description = "<What the switch turns on>"
```

| 键 | 含义 |
|----|------|
| `id` | 由小写字母、数字和连字符组成，不能与其他插件相同 |
| `name`、`description` | 显示在插件设置里，`description` 可以不写 |
| `version` | 插件的版本 |
| `api` | 插件接口的版本，即 `"0.1"` |
| `wasm` | 组件文件，是插件目录内的一个路径 |
| `hooks` | 插件可以在哪些钩子上被调用 |
| `enabled_by_default` | 写 `false` 时，插件在用户打开它的开关之前不启用；不写就是 `true` |
| `provides`、`requires` | `runtime:python` 这样的名字。插件 `requires` 的每个名字都要有一个已启用的插件 `provides`，它才会加载，并且排在那个插件之后 |
| `[[actions]]` | 插件设置里的一个按钮 |
| `[[settings]]` | 插件设置里的一个开关，`key` 由小写字母、数字和下划线组成 |
| `[steps]` | 插件用 `progress` 报告的每个步骤显示的文字，键是步骤的名字：`<step> = "<Text>"` |

- `name`、`description`、步骤的文字以及按钮和开关的 `title`、`description` 可以是一段文字，也可以是每种语言一段文字的表，例如 `name = { en = "Example", zh-CN = "示例" }`。ZapNG 显示界面语言对应的那一段，没有就显示英文的。
- 点击按钮时，ZapNG 用 `hook` 和空的 payload 调用组件的 `handle`，并显示它的回答；`hook` 必须是清单 `hooks` 中的一个。调用没有时间限制，见[长时间运行的插件](#长时间运行的插件)。
- 开关的状态保存为插件配置里的 `<setting>`，插件用宿主的 `plugin-config` 读到 TOML 文本形式的配置；没有设置过时取 `default`。
- 每次调用都会运行组件的一个新实例。插件要在两次调用之间保留的东西，得写进它的工作目录 `/work`，这也是它唯一能看到的目录。
- 其他目录和系统钥匙串只开放给随 ZapNG 附带的插件。你自己的插件如果在清单里写了 `[capabilities]`，就不会被加载。
- 随 ZapNG 附带的插件还会通过钩子 `migrate` 和清单里的 `[[migrations]]` 转换旧版本的配置，见[旧版本配置如何转换](design/configuration-migrations.md)。

<a id="the-plugin-settings"></a>

## 插件设置

“设置 > 插件”列出找到的插件，每个插件有它自己的开关、各个设置项的开关和各个按钮，未加载的插件会注明原因。这些开关的状态和插件的配置保存在 `zap-ng.toml` 里：

```toml
[plugins.<id>]
enabled = false
memory_limit = "512 MB"

[plugins.<id>.config]
<key> = "<value>"
```

同一页面上的“恢复…”用来恢复出厂设置。ZapNG 会删除它在这台电脑上保存的全部内容，然后像全新安装一样重新启动。被删除的有设置、主题、历史记录、会话、保存在系统钥匙串里的密钥、`~/.zap-ng/plugins` 里的插件，以及下载的附加组件。日志文件会保留。

<a id="a-plugin-that-runs-long"></a>

### 长时间运行的插件

插件没有运行时间限制。在插件运行期间，“设置 > 插件”会把它显示为“正在运行”，旁边有“停止”按钮，点击后插件立即停止。

如果插件连续 30 秒没有任何动静，既没有输出日志，也没有对 ZapNG 发起其他调用，它就会显示为“未响应”，同时出现一条通知，可以在通知里停止它，也可以忽略。这不等于插件已经卡死，它可能仍在后台计算。插件一有动静，就会重新显示为“正在运行”。选择“忽略”或关闭通知，插件会继续运行，在你下次启动它之前不再出现通知，“设置 > 插件”仍会把它显示为“未响应”，并保留“停止”按钮。等待系统钥匙串询问的时间不计入这 30 秒。

导入和旧版本配置的转换在主窗口打开之前进行。其中一项耗时超过一秒时，会出现一个小窗口显示它的进度。窗口采用你的主题，里面同样有“停止”按钮。只有在这个窗口无法显示、插件又未响应时，ZapNG 才会自行停止插件，让主窗口能够打开。

插件被 ZapNG 这样停止，或者自己崩溃时，主窗口打开后会有一个对话框说明情况。其中的文字记录了插件当时在做什么，可以交给排查问题的人。你可以选中并复制这些文字，也可以点击“保存到文件…”把它们保存下来。ZapNG 不会把它们发送到任何地方，其中也不含密钥、密码和你的主目录路径。日志中有同样的内容。

<a id="a-plugins-memory-limit"></a>

### 插件的内存上限

插件可以按需使用内存，最多不超过沙箱为每个插件提供的 4 GB。要限制它的内存用量，请在它所在的行中点击“设置…”打开该插件自己的页面，开启“内存上限”，再填入一个以 MB 或 GB 为单位的数值。该上限从插件下一次运行起生效，对内置插件同样适用。

超过上限的插件会被停止，并显示一条通知说明这一点。该插件当时正在替换的配置文件会保持完整，与点击“停止”后的情况相同。插件关闭期间，该上限仍然保留；你删除插件后，ZapNG 会在下次启动时清除它。

## 构建随附的插件

`script/build_plugins <DEST>` 构建 [`plugins/`](../../plugins) 里的插件，并把每个插件连同它的清单放进 `<DEST>/<id>`。
