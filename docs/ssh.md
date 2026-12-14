# SSH

<p align="right">
    <strong>English</strong> | <a href="./ssh.zh-CN.md">中文</a>
</p>

<a id="ssh-profiles"></a>

## SSH profiles

A profile is a host to connect to with its settings. Profiles live in groups, and a setting a profile leaves unset is taken from its group, then from the defaults for all profiles, so that a user name, a key or a jump host is set once for many hosts. The hosts of `~/.ssh/config` are listed too, in the group Imported from .ssh/config, and connect as `ssh <alias>` does.

| To | Do |
|----|----|
| Browse the profiles | Open the tree in the left panel (`ctrl-5` on macOS, `alt-5` on Linux). A double click or Enter connects; the menu of a row edits, duplicates, moves, hides or deletes it, and opens its files over SFTP |
| Get back into a zmx session | In the tree, the arrow before a profile lists its host's zmx sessions under it, with each session's working directory and clients; This computer, at the top when zmx is installed here, lists the local ones. A click on a session opens a tab attached to it, New zmx session creates one by name, and the buttons of a session's row detach its clients or end it |
| Connect quickly | Open the selector (`cmd-e` on macOS, `alt-shift-e` on Linux), type a part of a name or host, and press Enter. An address typed there, `[<USER>@]<HOST>[:<PORT>]`, connects without a profile |
| Manage them all | Settings > SSH profiles lists every profile and group, creates one from scratch or from an existing one, and holds the defaults and the options of the manager |

A profile is edited in a dialog with these tabs:

| Tab | Holds |
|-----|-------|
| General | How the host is reached (directly, through a jump host, a proxy command, a SOCKS or an HTTP proxy), the host, port and user, how to authenticate (password, private keys, the agent, keyboard-interactive), a shared credential, the root password, the zmx session to attach to, notes |
| Ports | The ports forwarded when the session starts: local, remote and dynamic (SOCKS) |
| Advanced | Agent and X11 forwarding, hiding the host's greeting, reusing one connection for further tabs, the directory to start in, the terminal type, keepalive and timeouts |
| Ciphers | The key exchange, host key, cipher, MAC and compression algorithms to allow; an empty list leaves the choice to ssh |
| Colors | The colour scheme of the profile's tabs |
| Login scripts | Text to send when the output shows an expected string |
| Input | What the backspace key sends |

Connections are made by the system's `ssh`. What it asks (a password, a key's passphrase, a one-time code, whether to trust a host key) is shown in a dialog of ZapNG's, where a password or passphrase can be remembered in the system keychain. When a host's key differs from the one known, ZapNG shows both fingerprints and connects only once you accept the new key.

A connected tab has a toolbar in a row above the terminal that names the host and reconnects, opens the host's files over SFTP, and lists the forwarded ports, where a forward can be added to or removed from the running session; its pin hides it until the pointer reaches the top of the tab. Its zmx button lists the host's zmx sessions, marking the one the tab is in, with each session's clients, foreground program, working directory and age: a click moves the tab into a session, and a session's buttons open it in a new tab, detach its other clients (zmx detaches them all, and the tab attaches again by itself) or end it after asking. Below the list, a name typed and Create and attach starts a new session in the tab. The list goes over the tab's own connection, without logging in again. When a session ends, the tab stays, closes or reconnects as the profile says. By default a tab whose connection is lost connects again by itself, waiting a little longer after each failed attempt (1 s at first, at most 30 s), until a connection opens, and gets back into the zmx session the tab was attached to (the one zmx last reported, also one switched to by hand; a session the user detached from is not attached again); the toolbar counts down to the next attempt, any key connects at once, and Esc, Ctrl-C or Stop reconnecting leaves the tab at its local shell. A tab closes only when its session is ended from inside, with `exit` or Ctrl-D.

The port forwarding panel, beside the profile tree in the left panel, lists every port ZapNG forwards. Persistent forwards come first: each runs an `ssh` of its own in the background, belongs to no tab and lasts until you stop it. Each shows whether it is connecting, forwarding or reconnecting, or the error that stopped it (a local port already in use, a login refused); opened, it shows what its `ssh` prints as it runs, and buttons to start, stop, restart or remove it. A forward that loses its connection connects again by itself, waiting a little longer after each attempt (1 s at first, at most 60 s). When ZapNG quits, the persistent forwards stop and stay listed, to be started again by hand. The + button makes a new one to a profile or a `user@host`. An `ssh` typed into a local shell that does nothing but forward ports (`ssh -N -L 8080:localhost:80 web-1`, also with `-f`) becomes such a forward instead of running in the tab: the terminal shows a short block with its title and whether it stands, which opens to the same details. Below come the ports each tab's connection forwards, under the tab's name: they end with their tab, and each can be made persistent or removed.

Beyond the settings named above, a profile can have:

- a zmx session, attached to after login, so that a restored tab comes back to the same shell;
- a shared credential, a user name with a password or a key that several profiles use;
- the root password, typed for you when `su` asks for it on that host.

The profiles are stored in `ssh-profiles.toml` beside the settings files, their passwords and passphrases in the system keychain. Settings > Cloud Sync can keep the profiles and their secrets in a secret gist, encrypted.

<a id="ssh-extension"></a>

## SSH extension

In an SSH session, a program on the host gives ZapNG what the shell alone can't: the files, the repository state, running commands for the agent. ZapNG's own is called zapify. It is downloaded from ZapNG's release, checked against the release's signed SHA-256, and kept in `~/.zap-ng/remote-server` on the host.

A warpified subshell on the host uses the extension too. A shell started inside the session, and the shell of a zmx session, use the session's connection. A shell of another user (`su`, `sudo -s`) uses zapify as well, running as that user, and nothing is installed for it: that user's own zapify where they have this version, else yours. Where that user has none and cannot enter your home directory, a copy of your install is kept under `/tmp` (or `/var/tmp`, `/dev/shm`) while that shell uses it, and removed afterwards. This needs zapify on your side, not Warp's extension. Shells in containers and on further hosts reached by `ssh` work without the extension.

ZapNG also speaks to Warp's official extension, which Warp installs in `~/.warp/remote-server`, for everything the two protocols share. With it, what ZapNG added is not available: the server file browser, chunked file transfer and remote image previews. ZapNG never changes Warp's install.

When a host has no zapify, ZapNG asks what to do: install zapify, use Warp's extension (offered where the host has it), or continue without an extension. With Remember for this host ticked, the answer is kept for that host, which is then not asked about again; Settings > Warpify lists these hosts, and removing one has it asked about again. Settings > Features has a switch that uses Warp's extension without asking wherever a host has it and no zapify. Where zapify can't be installed and the host has Warp's extension, ZapNG falls back to that. A chip of the prompt, with Warp's logo, says when Warp's extension serves the session; a switch in Settings > Features adds such a chip, with ZapNG's logo, for sessions zapify serves.

The original Zap's extension, which it installs in `~/.zap/remote-server`, is not compatible with zapify, and the two can't be installed on a host side by side. When a host that has no zapify still has the original Zap's extension, ZapNG says so and asks whether to uninstall it and install zapify: it then stops that extension, deletes `~/.zap/remote-server` and installs zapify. This is asked every time, also where zapify would otherwise be installed without asking; the other answers, using Warp's extension or continuing without one, leave the original Zap's extension as it is. If it can't be removed, zapify is not installed and the session goes on without an extension.
