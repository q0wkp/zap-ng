# Agents

<p align="right">
    <strong>English</strong> | <a href="./agents.zh-CN.md">中文</a>
</p>

## Model providers

agents talk to the providers you configure, with a built-in catalog of models, support for Ollama, an inspector for the requests sent, prompt overrides per profile, and redaction of secrets in what is sent.

Providers are added in the Providers page of the settings: + Add provider for one of your own, or Quick add for one from the built-in catalog of [models.dev](https://models.dev). A provider has a name, a base URL, an API key (left empty for a local provider such as Ollama), an API type, and its models, each with a display name, the model ID sent to the API, and its context and output sizes. Fetch from API fills in the models the provider reports. Disable keeps a provider's settings and key and hides its models from the model picker.

## CLI agents

CLI agents run in the terminal with ZapNG's agent interface, also inside zmx sessions.

<a id="mcp-servers"></a>

## MCP servers

An MCP server gives agents tools and data from outside ZapNG through the Model Context Protocol. Settings > MCP Servers lists the servers, adds one from its JSON definition (a command to run, or the URL of a server), and starts and stops them. A server's tools are available to the agents while it runs.

Servers you add there are stored with your other Drive objects, so [Drive sync](drive-sync.md) carries them to your other devices.

<a id="mcp-servers-from-other-agents"></a>

## MCP servers from other agents' files

ZapNG also reads the MCP servers configured in files, its own and those of other agents:

| Provider | For every project | In a repository |
|----------|-------------------|-----------------|
| ZapNG | `~/.zap-ng/.mcp.json` | `.warp/.mcp.json` |
| Claude | `~/.claude.json` | `.mcp.json` |
| Codex | `~/.codex/config.toml` | `.codex/config.toml` |
| Other agents | `~/.agents/.mcp.json` | `.agents/.mcp.json` |

Servers from the files of other agents are started automatically only when Auto-spawn servers from third-party agents is on in the settings. A server found inside a repository is never started by itself: enable it in Settings > MCP Servers once you trust the repository.
