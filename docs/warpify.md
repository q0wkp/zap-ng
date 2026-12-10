# Warpify

<p align="right">
    <strong>English</strong> | <a href="./warpify.zh-CN.md">中文</a>
</p>

To Warpify a shell is to give it ZapNG's shell integration: blocks, the input editor, completions and the agent. The shell a tab starts with has it from the beginning. A shell started inside it (a subshell, a shell on another host) is an ordinary program to ZapNG until it is Warpified. Settings > Warpify holds the options.

<a id="subshells"></a>

## Subshells

A subshell is a shell started from the shell of the tab: `bash` or `zsh` typed at the prompt, `docker exec -it <CONTAINER> bash` (also with `podman`, and with `run`), `poetry shell`, `pipenv shell`. Subshells running bash, zsh and fish can be Warpified; PowerShell subshells cannot.

When ZapNG recognizes a command that starts a subshell, it offers to Warpify it; Warpify subshell (`ctrl-i`) accepts. Once the session is Warpified, a block says so and shows a line to add to the subshell's startup file that Warpifies it automatically from then on.

| List in Settings > Warpify | Holds |
|----------------------------|-------|
| Added commands | Commands that start a subshell and that ZapNG is to offer to Warpify; a regular expression is allowed |
| Denylisted commands | Commands ZapNG never offers to Warpify |

In a subshell on another host, ZapNG runs commands in the background for completions, syntax highlighting and similar features.

<a id="ssh"></a>

## SSH sessions

An interactive `ssh` session is Warpified when Warpify SSH Sessions is on in Settings > Warpify. A program installed on the host, the SSH extension, then gives ZapNG what the shell alone cannot (files, the repository state, commands for the agent); [SSH extension](ssh.md#ssh-extension) says which extension is used and how it gets there.

| Setting in Settings > Warpify | Does |
|-------------------------------|------|
| Warpify SSH Sessions | Turns Warpifying SSH sessions on or off |
| Install SSH extension | What happens when a host has no extension: Always ask, Always install or Never install |
| SSH extension remembered by host | The hosts whose answer was remembered; removing one has it asked about again |
| Denylisted hosts | Hosts that are never Warpified; a regular expression is allowed. Never Warpify this host, in the question ZapNG asks, adds the host here |
| Reuse existing SSH ControlMaster | Attaches to a live ControlMaster you configured for the host instead of creating one of ZapNG's own; takes effect in new tabs |

Warpifying an SSH session through tmux is not available: sessions are Warpified through the SSH extension.
