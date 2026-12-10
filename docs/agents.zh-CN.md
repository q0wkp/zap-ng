# 智能体

<p align="right">
    <a href="./agents.md">English</a> | <strong>中文</strong>
</p>

## 模型提供商

智能体使用你配置的服务商，内置模型目录，支持 Ollama，可以查看发出的请求、按 profile 覆盖提示词，并对发出的内容做密钥脱敏。

提供商在设置的“提供商”页面里添加：“+ 添加提供商”用来加你自己的，“快速添加”用来从内置的 [models.dev](https://models.dev) 目录里加。一个提供商有名称、Base URL、API Key（Ollama 这样的本地提供商留空）、API 类型和它的模型，每个模型有显示名称、发给 API 的模型 ID、上下文和输出的大小。“从 API 抓取”会填入提供商报告的模型。“停用”会保留提供商的设置和密钥，只是把它的模型从模型选择器里隐藏。

## CLI agent

CLI agent 在终端里运行，并使用 ZapNG 的智能体界面，在 zmx 会话里也一样。

<a id="mcp-servers"></a>

## MCP 服务器

MCP 服务器通过 Model Context Protocol 把 ZapNG 之外的工具和数据提供给智能体。“设置 > MCP 服务器”列出这些服务器，可以用 JSON 定义添加一个（要运行的命令，或者服务器的 URL），也可以启动和停止它们。服务器运行期间，它的工具可供智能体使用。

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

只有在设置里打开“从第三方智能体自动启动服务器”之后，其他智能体配置文件里的服务器才会自动启动。在仓库里发现的服务器永远不会自己启动，请在信任这个仓库之后到“设置 > MCP 服务器”里启用它。
