# Warpify

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/warpify.md">中文</a>
</p>

To Warpify a shell is to give it ZapNG's shell integration: blocks, the input editor, completions and the agent. The shell a tab starts with has it from the beginning.

A shell started inside it (a subshell, a shell on another host) is an ordinary program to ZapNG until it is Warpified. Settings > Warpify holds the options.

<a id="subshells"></a>

## Subshells

A subshell is a shell started from the shell of the tab. Subshells running bash, zsh and fish can be Warpified, and ZapNG knows these commands that start one:

| Subshell | Commands |
|----------|----------|
| A shell | `bash`, `zsh`, `fish`, also by path |
| In a container | `docker exec -it <CONTAINER> bash`, `docker run`, and both with `podman` |
| Of an environment | `poetry shell`, `pipenv shell`, `aws-vault exec`, `flox activate` |
| Of another user | `su`, `sudo -s`, `sudo -i`, `sudo bash`, `doas -s` |

ZapNG Warpifies the subshell of such a command as soon as its prompt waits for input, after the password where `sudo` or `su` asks for one. Until then it offers to: Warpify subshell (`ctrl-i`) accepts.

The subshell is only offered, and not Warpified by itself:

- when Warpify subshells without asking is off in Settings > Warpify;
- for bash before 5.1, which gives no sign that it waits, in a container, on another host or under a `sudo` with a terminal of its own;
- after a command that is only like `ssh`: `gcloud compute ssh`, `eb ssh`, `doctl compute ssh`.

| List in Settings > Warpify | Holds |
|----------------------------|-------|
| Added commands | More commands that start a subshell, treated as the ones above; a regular expression is allowed |
| Denylisted commands | Commands whose subshell ZapNG neither Warpifies nor offers to; a regular expression is allowed |

<a id="ssh"></a>

## SSH sessions

An interactive `ssh` session is Warpified when Warpify SSH Sessions is on in Settings > Warpify, as it is by default.
A host under Denylisted hosts there is connected to with plain `ssh` and never Warpified; an entry is a regular expression matched against the host as typed and as the SSH configuration resolves it. The list takes effect in new tabs.

A program installed on the host, the SSH extension, then gives ZapNG what the shell alone cannot (files, the repository state, commands for the agent). [SSH extension](ssh.md#ssh-extension) says which extension is used and how it gets there.

| Setting in Settings > Warpify | Does |
|-------------------------------|------|
| Warpify SSH Sessions | Turns Warpifying SSH sessions on or off |
| Install SSH extension | What happens when a host has no extension: Always ask (the default), Always install or Never install |
| SSH extension remembered by host | The hosts whose answer was remembered; removing one has it asked about again |
| Reuse existing SSH ControlMaster | Attaches to a live ControlMaster you configured for the host instead of creating one of ZapNG's own; takes effect in new tabs |
