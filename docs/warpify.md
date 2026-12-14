# Warpify

<p align="right">
    <strong>English</strong> | <a href="./warpify.zh-CN.md">中文</a>
</p>

To Warpify a shell is to give it ZapNG's shell integration: blocks, the input editor, completions and the agent. The shell a tab starts with has it from the beginning. A shell started inside it (a subshell, a shell on another host) is an ordinary program to ZapNG until it is Warpified. Settings > Warpify holds the options.

<a id="subshells"></a>

## Subshells

A subshell is a shell started from the shell of the tab: `bash` or `zsh` typed at the prompt, `docker exec -it <CONTAINER> bash` (also with `podman`, and with `run`), `poetry shell`, `pipenv shell`, or a shell of another user (`su`, `sudo -s`, `sudo -i`, `doas -s`). Subshells running bash, zsh and fish can be Warpified; PowerShell subshells cannot.

When ZapNG recognizes a command that starts a subshell, it Warpifies the subshell as soon as its prompt waits for input, after a password where `sudo` or `su` asks for one. A shell that does not say when it waits for input (bash before 5.1) is offered instead: Warpify subshell (`ctrl-i`) accepts. So is every subshell when Warpify subshells without asking is off in Settings > Warpify. Once the session is Warpified, a block says so.

| List in Settings > Warpify | Holds |
|----------------------------|-------|
| Added commands | Commands that start a subshell and that ZapNG is to recognize; a regular expression is allowed |
| Denylisted commands | Commands whose subshell ZapNG neither Warpifies nor offers to |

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
