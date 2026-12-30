# SSH

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/ssh.md">中文</a>
</p>

<a id="ssh-profiles"></a>

## SSH profiles

A profile is a host to connect to with its settings. A setting a profile leaves unset is taken from its group, then from the defaults for all profiles.

The hosts of `~/.ssh/config` are listed too, in the group Imported from .ssh/config, and connect as `ssh <ALIAS>` does.

| To | Do |
|----|----|
| Browse the profiles | Open the tree in the left panel (`ctrl-5` on macOS, `alt-5` on Linux). A double click or Enter connects in a new tab, and Run in split pane, in the menu of a row, in a pane to the right of the focused pane, whatever it shows (a terminal, the settings, a file). The menu also edits, duplicates, moves, hides or deletes the profile, and opens its files over SFTP |
| Get back into a zmx session | In the tree, the arrow before a profile lists its host's zmx sessions; This computer, at the top when zmx is installed here, lists the local ones. A click on a session opens a tab attached to it, New zmx session creates one by name, and a session's buttons detach its clients or end it |
| Keep a running local shell in zmx | Right-click the terminal, Move into a zmx session: the shell and the program in it go on in a new session named after the program, and the pane attaches to it. Needs a zmx whose `zmx help` lists `--pty-fd` |
| Go to another zmx session from a terminal | The chip with the session's name, at the bottom right of the terminal, lists the other zmx sessions, as a right click on the terminal does; after an `ssh` to a further host, a heading names the host they are on. Choosing one moves the terminal into it without typing anything into a program the terminal runs; where that cannot be done, a new tab opens attached to the session, and the terminal is left as it is |
| Leave a zmx session | Detach from zmx session, in the menu of the same chip, takes this terminal alone out of the session, which goes on running. Needs a zmx whose `zmx version` lists `detach-client`; with an older one, or a session it started, the item is listed only where zmx is sure to get its own detach key |
| Connect quickly | Open the selector (`cmd-e` on macOS, `alt-shift-e` on Linux), type a part of a name or host, and press Enter. An address typed there, `[<USER>@]<HOST>[:<PORT>]`, connects without a profile |
| Manage them all | Settings > SSH profiles lists every profile and group, creates one from scratch or from an existing one, and holds the defaults and the options of the manager. The menu of a profile there runs it as well: Run in a new tab, Run in split pane in a pane to the right of the settings |

<a id="editing-a-profile"></a>

### Editing a profile

| Tab | Holds |
|-----|-------|
| General | How the host is reached (directly, through a jump host, a proxy command, a SOCKS or an HTTP proxy), the host, port and user, how to authenticate (password, private keys, the agent, keyboard-interactive), what happens when a session ends, notes, and the three fields below |
| Ports | The ports forwarded when the session starts: local, remote and dynamic (SOCKS) |
| Advanced | Agent and X11 forwarding, hiding the host's greeting, reusing one connection for further tabs, the directory to start in, the terminal type, keepalive and timeouts |
| Ciphers | The key exchange, host key, cipher, MAC and compression algorithms to allow; a list with nothing ticked leaves the choice to ssh |
| Colors | The colour scheme of the profile's tabs |
| Login scripts | Text to send when the output shows an expected string |
| Input | What the backspace key sends |

| Field | Does |
|-------|------|
| zmx session | Attached to after login, so that a restored tab comes back to the same shell |
| Shared credential | A user name with a password or a key that several profiles use |
| Root password | Offered when `su` asks for root's password on that host |

<a id="logging-in"></a>

### Logging in

Connections are made by the system's `ssh`. What it asks (a password, a key's passphrase, a one-time code, whether to trust a host key) is shown in a dialog of ZapNG's. A password or passphrase can be remembered there, in the system keychain.

When a connection in the background, such as a persistent forward, needs you to touch your security key, a dialog says so and closes once you have. An `ssh` in a tab says so in the terminal.

An `ssh <USER>@<HOST>` typed into a local shell gets the saved password of the one profile with that user, host and port that logs in with a password. With no such profile, or more than one, you type it.

When a host's key differs from the one known, ZapNG shows both fingerprints and connects only once you accept the new key.

<a id="session-toolbar"></a>

### The session toolbar

A tab with an SSH session has a toolbar above the terminal. It names the host and opens the host's files over SFTP.

| Button | Does |
|--------|------|
| Ports | Lists the forwarded ports; a forward can be added to or removed from the running session |
| zmx | Lists the host's zmx sessions. After an `ssh` typed in the tab to a further host, the sessions are that host's while its SSH extension is connected. The name beside the heading says whose they are |
| More | Opens a menu with Reconnect, which closes the tab's connection and connects again, and Disconnect, which closes it and leaves the tab at its local shell. Both ask first while the session is connected, and type nothing into it: a zmx session goes on running on the host |

Ports and zmx go over the tab's own connection, without logging in again. In a tab for a host of `~/.ssh/config` or for an `ssh` typed in the terminal, they log in once more when first used, which may ask for a password, a one-time code or a touch of the security key, unless Warpify or `ControlMaster` has that `ssh` share its connection. A port that `~/.ssh/config` itself forwards then stops only with the tab's `ssh`.

Settings > SSH profiles > Advanced holds the toolbar's options.

| Option | Does |
|--------|------|
| Always show the session toolbar | On by default. Turned off, the toolbar slides out from under the tab bar when the pointer moves onto the tab bar, stays while the pointer is on the tab bar or the toolbar, and hides once the pointer has left both. In a tab with several panes, only the focused pane's toolbar does so |
| Delay before the session toolbar hides (ms) | How long the toolbar stays after the pointer has left, 500 ms by default. Listed while the toolbar is not always shown |
| Animate the session toolbar | On by default. Turned off, the toolbar shows and hides at once instead of sliding. Listed while the toolbar is not always shown |
| Ask before reconnecting | On by default. Ticking "Don't show again" in the question and choosing Reconnect turns it off |
| Ask before disconnecting | On by default. Turned off the same way, with Disconnect |

| In the zmx list | Does |
|-----------------|------|
| A click on a session | Moves the tab into it without typing anything into a program the tab runs: zmx moves the tab's client, or a Warpified shell that waits at an empty prompt attaches. Where neither can be done, a new tab opens attached to the session, and this tab is left as it is. From a shell on another host than the list's, one entered with `sudo` or `su`, or one in a container, a click always opens the new tab. For a further host, the new tab connects as this one did, runs the `ssh` commands you typed on the way there, and then attaches |
| Detach the other clients | zmx detaches every client, and the tab attaches again by itself; where its shell is not Warpified, a new tab attaches |
| Kill | Ends the session and every program in it, after asking |
| Create and attach | Starts a session of the name typed, and gets into it as a click on a session does |

<a id="when-a-session-ends"></a>

### When a session ends

The profile's When a session ends decides what becomes of the tab:

| Value | The tab |
|-------|---------|
| Auto (the default) | Closes after `exit` or Ctrl-D, connects again by itself when the connection was lost, and otherwise stays |
| Keep | Stays |
| Reconnect | Connects again by itself |
| Close | Closes |

A tab that stays connects again at the next key. So does one whose connection never opened, whatever the profile says.

An `ssh` typed into a local shell connects again by itself when its connection was lost; ended any other way, it leaves the tab at its local shell. Where your SSH configuration sets no keepalive or connect timeout, a Warpified `ssh` takes those of the default profile settings.

A tab that connects again by itself waits 1, 2, 4, 8 and 15 s after the first failures, then 30 s after each, until a connection opens. Any key connects at once; Ctrl-C or Stop reconnecting leaves the tab at its local shell.

Once connected, the tab gets back into the zmx session it was attached to: the one zmx last reported, also one switched to by hand, but not one you detached from, nor one on a further host.

<a id="port-forwarding"></a>

### Port forwarding

The port forwarding panel, beside the profile tree in the left panel, lists every port ZapNG forwards.

| Forwards | Live |
|----------|------|
| Persistent forwards | Each in an `ssh` of its own in the background, belonging to no tab, until you stop it. When ZapNG quits they stop and stay listed, to be started again by hand |
| Forwards of tabs | With their tab. Each can be made persistent or removed |

To make a persistent forward, press + and name a profile or `<USER>@<HOST>`, or type an `ssh` that does nothing but forward ports into a local shell, also with `-f`:

```sh
ssh -N -L <LOCAL_PORT>:<TARGET_HOST>:<TARGET_PORT> <HOST>
```

It becomes a forward instead of running in the tab, and the terminal shows a block with its state.

A persistent forward shows its state or the error that stopped it (a local port already in use, a login refused); opened, it shows what its `ssh` prints. One that loses its connection connects again after 1 s, doubling to at most 60 s.

<a id="where-profiles-are-stored"></a>

### Where profiles are stored

The profiles are in the directory `ssh` beside the settings files, their passwords and passphrases in the system keychain.

| Path under `ssh/` | Holds |
|-------------------|-------|
| `profiles/<NAME>/profile.toml` | One profile. The directory is named after the profile and follows a rename; the profile is told by the `id` in the file |
| `profiles/<NAME>/memory.md` | The [memory](#host-memory) of that host |
| `openssh/<ALIAS>/memory.md` | The memory of a host of `~/.ssh/config` |
| `manager.toml` | The groups, the defaults, the shared credentials and the manager's options |

The files can be edited by hand, and a change is read at once. A `profile.toml` that cannot be read leaves out that profile alone; Settings > SSH profiles names it and the error.

After an update or an import, an `ssh-profiles.toml` beside the settings files is converted into the directory on start and kept as `ssh-profiles.toml.bak`. One that cannot be read stays as it is: Settings > SSH profiles shows the error, and changes to profiles are not saved until the file is repaired and ZapNG restarted. The layout, the conversion and the sync are described in full in [Where SSH profiles and host memory are kept](design/ssh-profile-storage.md).

Settings > Cloud Sync keeps the profiles, their secrets and the host memories in one of these:

| Sync Platform | Where | Encrypted |
|---------------|-------|-----------|
| GitHub, Gitee | A secret gist | The secrets and the memories |
| Drive storage | The storage set up for [Drive sync](drive-sync.md#storage) (S3, WebDAV or a gist), whether Drive sync is on or off | Everything, with the sync passphrase |

With Drive storage, a new device needs only the storage's settings and the passphrase: save them under Drive sync, choose Drive storage as the platform, and click Download.

Upload overwrites what is stored there and Download replaces every local profile and memory; neither can be undone. With Auto Sync on, a change is uploaded by itself, and what other devices uploaded is downloaded when ZapNG starts. Where the profiles changed on two devices, ZapNG asks instead of replacing either.

<a id="host-memory"></a>

### Host memory

Each host can have a memory: a text file of what holds for that host (where things are, how it is deployed, what to avoid). In an SSH session on the host, ZapNG's own agent is given it.

| To | Do |
|----|----|
| Read or change it | Edit memory, in the profile's menu in the SSH panel or in Settings > SSH profiles, opens the file in the editor |
| Have the agent add to it | Ask for it in the conversation, such as "remember that deploys here go through make". The agent appends one line, and only when asked; it never writes passwords, tokens or keys |

| Session | Memory |
|---------|--------|
| Opened from a profile or a host of `~/.ssh/config` | That host's |
| An `ssh` typed in a terminal | That of the one profile with the same host and port (and user, when the command names one), else that of the `~/.ssh/config` host named |
| A quick connect, or a typed `ssh` that fits no profile or several | None; saving the host as a profile gives it one |
| An `ssh` typed inside an SSH session | That of the one profile with the address and port (and user, when one is named) that the outer host resolves the command to, else none; the outer host's again after `exit` |

For an `ssh` typed inside an SSH session to a private address or a name without a domain, the profile must have the outer host as its jump host: the same address can be another machine in another network.

The agent is sent at most 8,192 bytes of a memory, from its beginning, and the agent's notes are refused once the file would pass that. Claude Code and Codex get no memory. A profile's Notes field is separate and never sent to a model.

<a id="ssh-extension"></a>

## SSH extension

In an SSH session, a program on the host, the SSH extension, gives ZapNG what the shell alone can't: the files, the repository state, running commands for the agent.

| Extension | On the host in | With it |
|-----------|----------------|---------|
| ZapNG SSH Extension | `~/.zap-ng/remote-server` | Everything |
| Warp SSH Extension, installed by Warp | `~/.warp/remote-server` | What the two protocols share: no server file browser, chunked file transfer or remote image previews. ZapNG never changes Warp's install |

ZapNG SSH Extension runs on Linux hosts (x86_64 and aarch64) and macOS hosts (Apple silicon and Intel). It is downloaded from ZapNG's release of the app's version and checked against that release's signed SHA-256. Where that release has none, the newest release's is installed, its SHA-256 taken as published. On every connection, the versions other clients left on the host are removed, except those still running.

The host downloads it itself; where it can't, ZapNG downloads it on this computer and sends it over. For a host without network access, download the extension for the host's platform beforehand in Settings > Add-on components. It is then installed without a network on either side, and ZapNG keeps the downloaded platforms at the app's version.

The page shows the SHA-256 of each downloaded file and whether it matches the one its release publishes on GitHub, which is looked up when the page opens, after a download and before the file is sent to a host. A file that doesn't match, or whose release has no valid signature, is disabled and never sent; download it again to replace it. Where GitHub can't be reached or no longer has that version, the verification is unknown, and the file is used as long as it matches the signed SHA-256 downloaded with it.

<a id="which-extension"></a>

### Which extension a session uses

When a host does not have ZapNG SSH Extension of the app's version, the first of these that applies decides:

1. The answer remembered for the host is Warp SSH Extension, which the host still has, or no extension.
2. Nothing is remembered, the host has Warp SSH Extension and Prefer Warp SSH Extension where a host has it is on: Warp SSH Extension is used.
3. The host has the original Zap's extension: ZapNG [asks about replacing it](#original-zap-extension).
4. The host has another version of ZapNG SSH Extension: it is updated without asking.
5. Install SSH extension says what happens; a remembered answer to install counts as Always install.

| Setting | In | Does |
|---------|----|------|
| Install SSH extension | Settings > Warpify | Always ask (the default), Always install or Never install |
| SSH extension remembered by host | Settings > Warpify | The hosts whose answer was remembered; removing one has it asked about again |
| Prefer Warp SSH Extension where a host has it | Settings > Features | Off by default |
| Show the ZapNG SSH Extension chip in SSH sessions | Settings > Features | Adds a chip with ZapNG's logo to the prompt of the sessions ZapNG SSH Extension serves. The chip with Warp's logo, for Warp SSH Extension, is always shown |

When ZapNG asks, the answers are to install ZapNG SSH Extension, to use Warp SSH Extension (offered where the host has it), or to continue without an extension. Remember for this host keeps the answer for that host.

Where ZapNG SSH Extension can't be installed, ZapNG uses a version of it installed on the host earlier, else Warp SSH Extension.

<a id="original-zap-extension"></a>

### The original Zap's extension

The original Zap's extension, in `~/.zap/remote-server`, is not compatible with ZapNG SSH Extension, and the two can't be installed on a host side by side.

On a host that has it, ZapNG asks whether to uninstall it and install ZapNG SSH Extension, also where the install or update would not be asked about.

Nothing is asked only with Install SSH extension set to Never install, on a host with nothing remembered that never had ZapNG SSH Extension.

| Answer | ZapNG |
|--------|-------|
| Uninstall and install | Stops that extension, deletes `~/.zap/remote-server` and installs ZapNG SSH Extension. If it can't be removed, nothing is installed and the session goes on without an extension |
| Use Warp SSH Extension, or continue without one | Leaves the original Zap's extension as it is |

<a id="shells-inside-the-session"></a>

### Shells started inside the session

A shell started inside an SSH session and Warpified there is served by the extension that the session already has. Nothing is installed for it, and nothing is asked.

| Shell | Its SSH extension |
|-------|-------------------|
| Of the same user: `bash`, `zsh`, the shell of a zmx session | The session's own connection; no new process on the host |
| Of another user: `su`, `sudo -s` | An extension of its own that runs as that user, so that it reads the files and runs the commands that user may |
| In a container | None |

The extension of another user's shell is started from the first of these that the user can run:

1. That user's own install in their home directory (`~/.zap-ng/remote-server`), when it is the version your session uses.
2. Your install. Root can always run it; another user can when your home directory lets them in.
3. A copy of your install in `/tmp`, else `/var/tmp`, else `/dev/shm`: the first that allows running programs.

The copy's directory is yours, and others can only read it. It is made when that shell starts using the extension, and removed when the shell exits, its tab closes or the connection drops.

When none of the three can be used, as on a host that mounts those directories `noexec`, that shell works without the extension.

- An SSH login as another user is a new session: its extension is asked about and installed as described above.
- An `ssh` typed inside the session to a further host is a new session too, and that host gets an extension of its own, asked about and installed as described above. The `ssh` runs on the host you typed it on, with that host's keys and configuration. The login chip shows the way, as in `bastion > dev@staging`, and after `exit` you are back on the host before.
- A further host gets its extension through the one of the host before it. That needs ZapNG SSH Extension of this version or later there; behind Warp SSH Extension or an earlier version, the `ssh` is plain SSH.
- If the connection to the host before is lost, the chip of the further host says what it waits for, and its extension comes back with that connection.
- A shell of another user gets an extension only when ZapNG SSH Extension serves your session, not with Warp SSH Extension.
- A session that fell back to an earlier version of ZapNG SSH Extension serves such shells only where that version can.
- The other user's extension is reached through a socket under `/tmp` that accepts that user alone.
- It exits 10 minutes after the last shell that used it.
- These shells are not offered the line that Warpifies a shell from its startup file.
