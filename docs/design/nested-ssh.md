# SSH from inside an SSH session

<p align="right">
    <strong>English</strong> | <a href="../zh_CN/design/nested-ssh.md">中文</a>
</p>

This page describes how a host reached by an `ssh` typed inside an SSH session (local > bastion > staging) gets the
SSH extension, for whoever works on that code. How to use SSH sessions is in [SSH](../ssh.md).

## What the first hop does, and what a further hop lacks

For an `ssh` typed in a local shell, the shell integration's `ssh` wrapper starts the connection as a ControlMaster
with a socket on this machine. Everything ZapNG then does on the host is a second `ssh` through that socket, started
on this machine: detecting the platform, checking for and installing the extension, starting its proxy, running the
session's background commands, and stopping the master at the end.

An `ssh` typed in the shell on the bastion runs on the bastion, with the bastion's OpenSSH, `~/.ssh/config`, DNS and
credentials. Its ControlMaster socket lies on the bastion, where no `ssh` started on this machine can use it. So for
a further hop each of those second `ssh` commands runs on the bastion instead, started by the bastion's SSH
extension, and its input and output travel on the connection ZapNG already has to that extension. This byte stream
is a tunnel.

The user's terminal is not used for it, and no port is opened on any host.

## The parts

| Part | Where | What it does |
|------|-------|--------------|
| The `ssh` wrapper in a shell on a host | `app/assets/bundled/bootstrap/bash_body.sh`, `zsh_body.sh` | Runs the typed `ssh` as a ControlMaster on that host and tells ZapNG the socket |
| The preamble | `app/src/terminal/writeable_pty/nested_ssh.rs` | Turns the wrapper on in a shell on a host, with the settings a local shell has in its environment |
| Tunnels, the extension's side | `app/src/remote_server/tunnels.rs` (`Tunnels`) | Runs `ssh` through a socket on its host and carries the command's three streams |
| Tunnels, ZapNG's side | `crates/remote_server/src/client/tunnel.rs` (`Tunnel`) | The streams of one such command as a reader, a writer and a process |
| Routes and hops | `crates/remote_server/src/nested.rs` | Names a socket on a host, finds the extension that reaches it, and records each hop's path and state |
| The zmx list | `app/src/ssh_profiles/session_toolbar.rs` (`zmx_host`), `app/src/ssh_profiles/zmx_sessions.rs` (`ZmxHost::Further`, `ZmxRoute::Further`) | Lists the zmx sessions of the hop the shell is on and runs zmx's commands there |
| The way of a new tab to a hop | `app/src/ssh_profiles/further_host.rs` (`WayToFurtherHost`) | Runs the typed `ssh` lines one after the other, then the attach |
| The session's controller | `app/src/terminal/writeable_pty/remote_server_controller.rs` | Accepts a hop, hands it the parent's connection, and connects it again after the parent |

## How a hop gets the extension

1. When ZapNG writes the shell integration into a bash or zsh on a host, it first writes one line that sets
   `ZAP_NG_NESTED_SSH=1`, `WARP_USE_SSH_WRAPPER=1`, `SSH_SOCKET_DIR="$HOME/.ssh"` and the wrapper's settings
   (keepalives, the connect timeout, reusing a ControlMaster, the Warpify denylist). It does so only when the
   extension that serves this shell reports the capability `tunnel`, and SSH Warpification is on.
2. The user types `ssh staging`. The wrapper runs it as it does locally: a ControlMaster at
   `~/.ssh/<session number>` on the bastion (or the user's own master, where reuse is on), a probe of the login shell,
   then the interactive `ssh` that sends the SSH hook.
3. In the hook the wrapper names the socket `/zap-ng-nested/<session number of the bastion's shell><path of the
   socket on the bastion>`. No such path exists on this machine, so it cannot be taken for a local socket. The hook
   also says where the `ssh` leads as the bastion resolves it, by which the agent finds the
   [memory of the new host](ssh-profile-storage.md#the-memory-of-a-nested-host).
4. The controller accepts the hop when the session named in the path is one of the sessions around the new one in
   the same pane, and the extension serving it has tunnels. It records the hop and gives the route that session's
   connection.
5. From here on the first hop's code runs unchanged. Wherever it would start `ssh` with the socket's path, the path
   is looked up (`nested::route_for`), and for a socket on a host the command goes through a tunnel instead. The
   platform is detected, the install mode and the answer remembered for the host apply, the prompt is the same, and
   the extension is installed by the same script, with the upload from this machine as the same fallback (through
   a tunnel into `cat` in place of `scp`).
6. The proxy of the new host's extension is started through a tunnel as well, and its standard input and output
   are the connection.

A shell of the same user started on the bastion (`bash`, `zsh`, the shell of a zmx session) shares the bastion
session's connection, so an `ssh` typed there is a hop through that connection too. The shell of another user
(`su`, `sudo -s`) has an extension of its own running as that user, which reaches that user's sockets.

## Tunnels

A tunnel is asked for with the socket's path on the extension's host, a purpose and a command. The extension runs

```
ssh -o BatchMode=yes -o ControlMaster=no -o ForwardAgent=no -o ClearAllForwardings=yes \
    -q -o PasswordAuthentication=no -o ForwardX11=no -o ControlPath=<socket> placeholder@placeholder <command>
```

or, for the purpose of stopping a master, the same with `-O exit` and no command.

- The destination names no host, and `BatchMode` forbids every prompt: without a live master behind the socket the
  command fails. A tunnel can only join a connection the user's own `ssh` made and authenticated.
- The socket's path must be absolute and free of control characters, so that it cannot be read as an option.
- Input, output and error output each have a window of 256 KiB (`WINDOW`) and travel in pieces of at most 32 KiB
  (`MAX_CHUNK`). A side sends only what the other has room for. The reader grants more once 64 KiB were taken out
  of its buffer; the extension grants input back as it is written to the command.
- A client that sends past its input window loses the tunnel.
- A tunnel belongs to the connection that opened it. When that connection closes, its tunnels' commands are stopped.
- When the command ends, the extension reports its exit code. A tunnel whose own connection was lost ends with
  code 255, the code OpenSSH gives for a lost connection, so the code written for a local `ssh` reads it alike.

## Protocol and older extensions

The messages are additions to the remote server protocol, numbered from 1000 as ZapNG's other additions:

| Message | In | Number |
|---------|----|--------|
| `OpenTunnel` | `SessionScopedRequest` | 1010 |
| `TunnelInput`, `TunnelWindow`, `CloseTunnel` | `Notification` | 1000, 1001, 1002 |
| `OpenTunnelResponse`, `TunnelOutput`, `TunnelWindow`, `TunnelClosed` | `ServerMessage` | 1006, 1007, 1008, 1009 |
| `capabilities` | `InitializeResponse` | 1000 |

An extension says in its answer to the handshake what it can do beyond the base protocol; this one names `tunnel`.
An older ZapNG SSH Extension and Warp SSH Extension name nothing. ZapNG then sends none of the tunnel messages and
does not turn the wrapper on in that host's shells, so an `ssh` typed there is plain SSH.

## States of a hop

| State | Extension chip | What happens |
|-------|----------------|--------------|
| Served | The extension's chip, as on a first hop | Files, commands and the agent's context are the new host's |
| No extension | None | The host's answer was to continue without one, the install failed, or the parent has no tunnels: a plain SSH session |
| Waiting for its parent | "Waiting for <host>" | The parent's connection to its extension was lost; the hop's tunnel went with it |

The SSH chip of a hop shows the hosts on the way and the login on the last, `bastion > dev@staging`.

- After `exit`, the hop's connection is closed and its master stopped through a tunnel. The bastion's session was
  never changed, so the prompt is served by the bastion's extension again.
- When a parent's connection is lost, each hop behind it ends with code 255 and is marked as waiting. When the
  parent is connected again, the hops that waited for it are connected again through new tunnels, and each of
  those does the same for the hops behind it: a chain comes back from the first host outwards.
- A hop is connected again only while its SSH session in the terminal is still alive. When the first hop's network
  connection is lost, the terminal's `ssh` ends and every hop with it; the tab's reconnection starts the first hop
  again and does not type the further `ssh` commands.

## The zmx sessions of a hop

The session toolbar's zmx list, and the terminal's own zmx menus, are those of one host at a time. Going outward from
the shell at the prompt, it is the first hop whose extension is connected; where none is, it is the host the tab's own
`ssh` reached. So a third host without an extension shows the second one's sessions, and a shell under `sudo` or in a
container shows those of the user who logged in to its host. The toolbar puts the host's name beside the list's
heading; the menus have a heading with it only while the terminal has a shell on more than one host. The list is
looked at again whenever another shell comes to the prompt or an extension connects or is lost, so an open list
changes host by itself, and a question about ending a session of the host before is dropped.

Two hosts often have a zmx session of the same name, and zmx numbers its clients from 1 in every session, so
neither tells the hosts apart. Every row and every action carries its host (`ZmxHost`):

- zmx's commands (listing, ending, detaching, moving a client) go through the hop's route, that is through a tunnel.
  Where the route has gone, nothing runs; a command never goes to another host in its place.
- The terminal remembers a zmx client per `ssh` (`zmx::Attachment`, a stack in `TerminalModel`). A report that
  arrives while a command runs in a shell behind a newer `ssh` is a client there, and the client around it stays as it
  was. When zmx is asked to move a client, the terminal is told which one first, since the moved client's report looks
  the same as a new client's.
- An attach is typed only where the shell at the prompt is the one the hop's `ssh` logged in to, or was entered
  from it by the same user through shells alone. In any other place a new tab is opened.
- Only the zmx sessions of the tab's own host are remembered for the reconnection of a lost connection, which starts
  the first hop alone.

A new tab for a session of a hop starts the tab's own connection, without the zmx session its profile attaches to, and
runs the `ssh` lines typed on the way. Each line runs only at the prompt of the shell the one before logged in to;
when a line's `ssh` ends without such a shell, the rest is given up and the tab stays where it is. Where a line does
more than one plain `ssh`, or was typed as another user, running it again is not sure to lead to the same place: no
tab is opened and a message says so.

## Security

- Private keys stay where they are. The `ssh` typed on the bastion authenticates with what the bastion has.
- Agent forwarding is never turned on: the typed `ssh` gets the options the user gave it, and a tunnel's `ssh` is
  given `ForwardAgent=no`.
- A changed host key is refused by the typed `ssh` as always. Nothing ZapNG adds touches host key checking, and a
  tunnel's `ssh` makes no connection of its own.
- Passwords saved in ZapNG are answers to the prompts of an `ssh` started on this machine. An `ssh` on a host asks
  in the terminal.
- A shell cannot name another pane's connection: the session in the socket's name must be around the new session.
- Any failure on the way (no socket directory, a refused tunnel, a failed install) leaves the plain SSH session.
