# 智能体

<p align="right">
    <a href="../agents.md">English</a> | <strong>中文</strong>
</p>

## 模型提供商

ZapNG 自己的智能体使用你在“设置 > 提供商”里添加的模型提供商，添加的步骤如下：

1. 点“+ 添加提供商”，或者在“快速添加”里选一个。
2. 填写名称、接口地址、API 密钥（Ollama 这样的本地提供商留空）和 API 协议。
3. 点“从 API 同步”取回提供商报告的模型，或者用“+ 添加模型”逐个添加，每个模型要填显示名、发给 API 的模型 ID，以及按 token 计的上下文和输出大小。
4. 点“保存”。

每次点“从 API 同步”，之前同步进来、但这次 API 没有列出的模型会被删掉，你自己添加的模型会保留。

“停用”会保留提供商的设置和密钥，只把它的模型从模型选择器里隐藏。

提供商保存在 `zap-ng.toml` 的 `providers` 下，API 密钥保存在系统钥匙串里。

“快速添加”列出的是 [models.dev](https://models.dev) 的目录。ZapNG 内置了一份，打开这个页面时还会下载最新的一份，保留 24 小时。`zap-ng.toml` 里有两项设置可以改变这一点：

| 设置 | 默认值 | 含义 |
|------|--------|------|
| `byop.models_dev.download` | `true` | 是否下载目录 |
| `byop.models_dev.url` | `https://models.dev/api.json` | 从哪里下载 |

命令面板里的“打开 BYOP 请求检查器”会列出它打开期间发给提供商的请求。

敏感信息脱敏默认关闭，打开后，ZapNG 检测到的密钥在发给提供商的每个请求里都会被遮住。在“设置 > 隐私”里打开它，也可以在那里添加自己的规则。

<a id="prompts"></a>

## 提示词

智能体有七个提示词。要替换其中一个，就在“设置 > 配置”里打开一个配置，在“提示词”下把“内置”换成一个文件。这些文件是放在 `~/.zap-ng/prompts` 里的模板，点“打开提示词文件夹”可以看到这个目录；模板可以引用内置模板，也可以用 `custom/<path>` 引用这个目录里的其他文件。

智能体的系统提示词还可以使用提示词配置。它是同一目录里的一个 TOML 文件，只写与内置的 [`agent_prompt.toml`](../../app/src/ai/agent_providers/prompts/agent_prompt.toml) 不同的部分。“新建配置”会打开它的编辑器，编辑器里的“编辑配置文件”则直接打开这个文件：

```toml
# Leaves a built-in section out.
[[section]]
name = "url_safety"
enabled = false

# Adds a section. Sections are joined by ascending order.
[[section]]
name = "<name>"
order = 150
when = "always"
text = '''
<Text>
'''

# Gives traits to the models whose ID contains one of the texts.
[[model]]
id_contains = ["<text>"]
tool_calls = "serial"
```

一个模型只适用第一条匹配它的 `[[model]]` 规则，你写的规则排在内置规则之前：

| `[[model]]` 的键 | 取值 | 含义 |
|------------------|------|------|
| `id_contains` | 若干段文字 | 模型 ID 含有其中一段；不写这个键就匹配所有模型 |
| `api` | 一种 API 协议，例如 `"ollama"` | 模型通过这种协议提供 |
| `tool_calls` | `"parallel"`、`"serial"` | 一次回复里发出多个工具调用，或者每条消息一个 |
| `persistence` | `true`、`false` | 要求模型把任务做完 |
| `response_channels` | `true`、`false` | 模型分开写过程说明和最终回复两个通道 |
| `lean` | `true`、`false` | 本地小模型，只给身份说明和工具指引 |

| 小节的 `when` | 哪些模型会得到这个小节 |
|---------------|------------------------|
| `always` | 所有模型 |
| `full`、`lean` | 没有 `lean` 特性的模型，或者有这个特性的模型 |
| `parallel_tool_calls`、`serial_tool_calls`、`persistence`、`response_channels` | 有这项特性而且没有 `lean` 的模型 |

改动从下一个请求起生效。文件无法使用时，ZapNG 会改用内置提示词。

在 SSH 会话中，ZapNG 自己的智能体还会获得[该主机的记忆](ssh.md#主机记忆)；你要求它为这台主机记住某件事时，它会把内容追加到记忆里。

## 命令权限

“设置 > 命令权限”中有三个列表，对 ZapNG 自己的智能体的每个配置都生效，Claude Code 和 Codex 则[遵循各自的规则](#claude-code-和-codex-的权限)。一条命令同时出现在多个列表中时，以本表中排在前面的列表为准：

| 列表 | 智能体 | `zap-ng.toml` 中 `[agent]` 下的键 |
|------|-----------|--------------------------------------|
| 命令拒绝列表 | 即使你已经批准，也绝不会运行该命令 | `command_deny_list` |
| 命令询问列表 | 运行该命令前会先询问，自动批准时也不例外 | `command_ask_list` |
| 命令允许列表 | 无需询问即可运行该命令 | `command_allow_list` |

未出现在任何列表中的命令，按该智能体配置的“执行命令”权限处理。你自己输入的命令不在检查范围内。

每个条目都是一个正则表达式，必须匹配整条命令。命令行会按 `|`、`&&`、`||`、`;`、`&`、换行符和 `$(...)` 拆分，检查每条命令时，都会先去掉其开头的 `VAR=value` 赋值：

```toml
[agent]
command_deny_list = ['git push .*--force.*', 'mkfs.*']
```

在文件中设置的列表会取代 ZapNG 自带的列表。

### 询问列表

该列表初始包含 `rm`、`curl`、`ssh` 以及 shell 等条目。

- 要停止对某个条目的询问，请在卡片上勾选“此窗格内不再询问”，然后接受。之后，与该条目匹配的命令会在该窗格内直接运行，不再询问，而由该窗格拆分出的窗格会再次询问。ZapNG 重启或该窗格的对话被清除时，这一选择会被忘记。
- 开启列表下方的“自动批准时直接执行询问列表中的命令”后，自动批准时不再询问。

### 拒绝列表

该列表初始包含以下条目：用 `rm` 删除 `/`、主目录或其中的全部内容，运行 `mkfs`，用 `dd` 写入磁盘，以及 fork 炸弹。

写在 `sudo`、`doas`、`env`、`nohup`、`time`、`nice` 等命令后面的命令、用路径指定的命令（`/sbin/mkfs`）和部分内容带引号的命令，条目同样能匹配。

这份列表用于防止误操作，并不是沙箱。它看不到脚本、别名、`sh -c '...'` 或 `eval` 实际运行的命令。

要让容器中的智能体运行被某个条目拒绝的命令，请在该条目上勾选“在沙箱中放行”。这个选项只对用 `zap-ng agent run --sandboxed` 启动的智能体有效。一条命令匹配多个条目时，每个条目都需要勾选。在 `zap-ng.toml` 中，这些条目还会出现在第二个列表里：

```toml
[agent]
command_deny_list_allowed_in_sandbox = ['mkfs.*']
```

## 文件权限

智能体读取或搜索文件之前是否询问，由配置中的“读取文件”权限决定。询问时，在卡片上勾选“此窗格内不再询问”再接受，智能体之后在该窗格内读取任何文件都不再询问，直到 ZapNG 重启或该窗格的对话被清除。

<a id="claude-code-and-codex"></a>

## Claude Code 和 Codex

Claude Code 和 Codex 可以代替 ZapNG 自己的智能体，在智能体视图里运行一个对话。它们各自需要 `PATH` 上有对应的 ACP 适配器：

```sh
npm install -g @agentclientprotocol/claude-agent-acp
npm install -g @agentclientprotocol/codex-acp
```

没有适配器时，智能体改在终端里运行，后续消息不能附带文件。

- “设置 > ZapNG 智能体”里的“默认智能体”决定新对话用哪个智能体，可以选“ZapNG 自己的智能体”（默认）、Claude Code、Codex 或“每次都询问”。
- 在对话里，可以用智能体输入框里的选择器或者 `/harness <zapng|claude|codex>` 切换智能体。
- 切换在你发出下一条消息时生效，完整的对话会发给新的智能体；对话超过 100,000 个 token 时，ZapNG 自己的智能体会先压缩它。

### Claude Code 和 Codex 的权限

使用 ACP 适配器时，Claude Code 和 Codex 遵循各自设置中的权限规则。它们请求权限时，会出现一张卡片，列出请求的内容和该智能体给出的选项。如果你没有作答，而是发出了一条新消息，该请求会被拒绝。

Codex 启动时处于 Auto review 模式，大多数请求由它自己决定。

要让请求不经卡片直接通过，请在智能体输入框里打开自动批准。在输入框下方点右键，选“本会话自动批准”，则对该窗格之后的对话也生效。以下三类请求不会直接通过：

| 请求 | 自动批准时 |
|---------|--------------------|
| [命令拒绝列表](#命令权限)中的命令 | 拒绝 |
| 命令询问列表中的命令 | 显示在卡片上，除非已开启“自动批准时直接执行询问列表中的命令” |
| 对 MCP 配置文件的更改 | 拒绝 |

`zap-ng agent run` 按自动批准的方式处理请求，但会拒绝询问列表中的命令。

## CLI agent

CLI agent 在终端里运行，并使用 ZapNG 的智能体界面，在 zmx 会话里也一样。它们的选项在“设置 > 第三方 CLI 智能体”里。

<a id="mcp-servers"></a>

## MCP 服务器

“设置 > MCP 服务器”列出 MCP 服务器，可以用 JSON 定义添加一个（要运行的命令，或者服务器的 URL），也可以启动和停止它们。

在那里添加的服务器和其他 Drive 对象存在一起，所以 [Drive 同步](drive-sync.md)会把它们带到你的其他设备上。

<a id="mcp-servers-from-other-agents"></a>

## 来自其他智能体配置文件的 MCP 服务器

ZapNG 还会读取配置文件里的 MCP 服务器，包括它自己的文件和其他智能体的文件：

| 提供方 | 对所有项目生效 | 在仓库里 |
|--------|----------------|----------|
| ZapNG | `~/.zap-ng/.mcp.json` | `.warp/.mcp.json` |
| Claude | `~/.claude.json` | `.mcp.json` |
| Codex | `~/.codex/config.toml` | `.codex/config.toml` |
| 其他智能体 | `~/.agents/.mcp.json` | `.agents/.mcp.json` |

只有在“设置 > MCP 服务器”里打开“自动启动来自第三方智能体的服务器”之后，其他智能体配置文件里的服务器才会自动启动。在仓库里发现的服务器不会自己启动，请在信任这个仓库之后，到同一页的“检测自”下面启用它。
