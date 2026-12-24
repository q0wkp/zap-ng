# Agents

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/agents.md">中文</a>
</p>

## Model providers

ZapNG's own agent talks to the model providers you add in Settings > Providers:

1. Click + Add provider, or pick a provider under Quick add.
2. Fill in the name, the base URL, the API key (empty for a local provider such as Ollama) and the API type.
3. Click Sync from API to take the models the provider reports, or + Add model for each: a display name, the model ID sent to the API, and the context and output sizes in tokens.
4. Click Save.

Each Sync from API removes the models an earlier sync added that are missing from the API's list; models you added stay.

Disable keeps a provider's settings and key and hides its models from the model picker.

Providers are kept in `zap-ng.toml` under `providers`, and their API keys in the system keychain.

Quick add lists the catalog of [models.dev](https://models.dev): the copy built into ZapNG, or the one ZapNG downloads when the page opens and keeps for 24 hours. Two settings in `zap-ng.toml` change that:

| Setting | Default | Meaning |
|---------|---------|---------|
| `byop.models_dev.download` | `true` | Whether the catalog is downloaded |
| `byop.models_dev.url` | `https://models.dev/api.json` | Where it is downloaded from |

Open BYOP request inspector, in the command palette, lists the requests sent to your providers while it is open.

Secret redaction, off by default, masks the secrets ZapNG detects in every request to a provider. Turn it on in Settings > Privacy, which also takes patterns of your own.

<a id="prompts"></a>

## Prompts

To replace one of the agent's seven prompts, open a profile in Settings > Profiles and choose a file under PROMPTS in place of Built-in. The files are templates in `~/.zap-ng/prompts`, which Open prompts folder shows; a template can include the built-in templates and, as `custom/<path>`, other files of that directory.

The agent system prompt can also take a prompt configuration, a TOML file in the same directory that holds only what differs from the built-in [`agent_prompt.toml`](../app/src/ai/agent_providers/prompts/agent_prompt.toml). New configuration opens an editor for one, and Edit configuration file there opens the file itself:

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

The first `[[model]]` rule that matches a model applies, yours before the built-in ones:

| Key of `[[model]]` | Values | Meaning |
|--------------------|--------|---------|
| `id_contains` | Texts | The model's ID contains one of them; without the key, every model |
| `api` | An API type, such as `"ollama"` | The model is served through it |
| `tool_calls` | `"parallel"`, `"serial"` | Several tool calls in one response, or one a message |
| `persistence` | `true`, `false` | The model is told to carry the work through |
| `response_channels` | `true`, `false` | The model writes to separate commentary and final channels |
| `lean` | `true`, `false` | A small local model, given identity and tool guidance only |

| `when` of a section | Models that get the section |
|---------------------|-----------------------------|
| `always` | All |
| `full`, `lean` | Those without, or with, `lean` |
| `parallel_tool_calls`, `serial_tool_calls`, `persistence`, `response_channels` | Those with that trait and without `lean` |

An edit applies to the next request. A file that cannot be used falls back to the built-in prompt.

In an SSH session, ZapNG's own agent is also given the [memory of that host](ssh.md#host-memory), and adds to it when you ask it to remember something for the host.

## Command permissions

Settings > Command permissions has three lists, which hold for every profile of ZapNG's own agent; Claude Code and Codex [follow their own rules](#permissions-of-claude-code-and-codex). A command on several of them follows the first in this table:

| List | The agent | Key under `[agent]` in `zap-ng.toml` |
|------|-----------|--------------------------------------|
| Command deny list | never runs the command, even with your approval | `command_deny_list` |
| Command ask list | asks before it runs the command, also on auto-approve | `command_ask_list` |
| Command allow list | runs the command without asking | `command_allow_list` |

A command on none of them follows the profile's Execute commands permission. What you type yourself is not checked.

Each entry is a regular expression that must match a whole command. A command line is split at `|`, `&&`, `||`, `;`, `&`, line breaks and `$(...)`, and each command is checked without its leading `VAR=value` assignments:

```toml
[agent]
command_deny_list = ['git push .*--force.*', 'mkfs.*']
```

A list set in the file replaces the one ZapNG starts with.

### The ask list

It starts with entries such as `rm`, `curl`, `ssh` and the shells.

- To stop the questions for one entry, check Don't ask again in this pane on the card, then accept. Commands that match that entry then run without asking in that pane, and a split of it asks again. ZapNG forgets the choice when it restarts or the pane's conversations are cleared.
- Let auto-approve run commands on the ask list, under the list, stops the questions under auto-approve.

### The deny list

It starts with entries for deleting `/`, your home directory or all that is in either with `rm`, for `mkfs`, for `dd` writing to a disk, and for the fork bomb.

An entry also matches a command behind `sudo`, `doas`, `env`, `nohup`, `time`, `nice` and similar wrappers, one given by its path (`/sbin/mkfs`), and one with quoted words.

The list guards against mistakes and is not a sandbox. It does not see what a script, an alias, `sh -c '...'` or `eval` runs.

To let an agent in a container run what an entry refuses, check Allow in a sandbox on the entry. It holds for agents started with `zap-ng agent run --sandboxed` only, and a command that several entries match needs it on each of them. In `zap-ng.toml` these entries are also in a second list:

```toml
[agent]
command_deny_list_allowed_in_sandbox = ['mkfs.*']
```

## File permissions

The Read files permission of a profile decides whether the agent asks before it reads or searches files. When it asks, check Don't ask again in this pane on the card and accept: the agent then reads any file without asking in that pane, until ZapNG restarts or the pane's conversations are cleared.

<a id="claude-code-and-codex"></a>

## Claude Code and Codex

Claude Code and Codex can run a conversation of the agent view in place of ZapNG's own agent. Each needs its ACP adapter on `PATH`:

```sh
npm install -g @agentclientprotocol/claude-agent-acp
npm install -g @agentclientprotocol/codex-acp
```

Without its adapter an agent runs in the terminal, and follow-ups cannot carry file attachments.

- Default agent, in Settings > ZapNG Agent, sets the agent of a new conversation: ZapNG's own agent (the default), Claude Code, Codex, or Ask every time.
- Inside a conversation, the selector in the agent input or `/harness <zapng|claude|codex>` switches agents.
- A switch takes effect with your next message and sends the full conversation to the new agent; past 100,000 tokens, ZapNG's own agent compacts it first.

### Permissions of Claude Code and Codex

With their ACP adapters, Claude Code and Codex follow the permission rules in their own settings. When one of them asks for a permission, a card shows the request with the agent's own choices. If you send a message instead of answering, the request is refused.

Codex starts in its Auto review mode, where it decides on most requests itself.

To let requests through without a card, turn on auto-approve in the agent input. Auto-approve for this session, in the right-click menu below the input, also covers the pane's later conversations. Three kinds of request are held back:

| Request | Under auto-approve |
|---------|--------------------|
| A command on the [command deny list](#command-permissions) | Refused |
| A command on the command ask list | Shown on a card, unless Let auto-approve run commands on the ask list is on |
| A change to an MCP configuration file | Refused |

`zap-ng agent run` treats requests as under auto-approve, but refuses commands on the ask list.

## CLI agents

CLI agents run in the terminal with ZapNG's agent interface, also inside zmx sessions. Their options are in Settings > Third party CLI agents.

<a id="mcp-servers"></a>

## MCP servers

Settings > MCP servers lists the MCP servers, adds one from its JSON definition (a command to run, or the URL of a server), and starts and stops them.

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

Servers from the files of other agents are started automatically only when Auto-spawn servers from third-party agents is on in Settings > MCP servers. A server found inside a repository is never started by itself: enable it there, under Detected from, once you trust the repository.
