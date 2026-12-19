# Troubleshooting

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/troubleshooting.md">中文</a>
</p>

If none of this helps, [open an issue](https://github.com/q0wkp/zap-ng/issues/new/choose) and attach the logs. View ZapNG logs in the command palette packs them into a zip archive; the log file itself is `~/Library/Logs/zap-ng.log` on macOS and `~/.local/state/zap-ng/zap-ng.log` on Linux.

<a id="slow-shell-startup"></a>

## The shell takes a long time to start

ZapNG shows the first prompt once the shell has run its startup files. When that takes long, a banner says so, and its Show initialization block shows what the startup files have printed so far.

- Look in that output for a command that waits for input or for the network.
- Otherwise start the shell with an empty startup file and, if the delay is gone, put its lines back half at a time.

The banner Your shell configuration is incompatible with ZapNG also leads here: a line of the startup files sets the shell up in a way ZapNG cannot work with. Find it the same way, half at a time.

With Shell prompt (PS1) chosen under Edit prompt, oh-my-zsh, Starship and Powerlevel10k work. A banner says so when the prompt is Pure, which is not supported, or a Powerlevel10k too old for ZapNG, which has to be [updated](https://github.com/romkatv/powerlevel10k#how-do-i-update-powerlevel10k).

<a id="shell-exited"></a>

## The shell exited prematurely

| Banner | Means | Shows under it |
|--------|-------|----------------|
| Shell process exited prematurely! | The shell ended while it was starting and being Warpified | What the shell and ZapNG's startup script printed |
| Shell process could not start! | The shell's process could not be started at all | The error; Copy error copies it |

What is shown usually names the cause:

- A line of your startup file that fails or calls `exit`: run the shell in another terminal to see the same error, and correct the file.
- A shell that is not installed where the setting points: check Settings > Features > Default shell for new sessions.

File issue in the banner opens ZapNG's issue form; include what the banner shows.

<a id="ssh-completions"></a>

## Completions fail in an SSH session

Without the SSH extension, ZapNG runs the commands behind completions over the session's own connection, shared through OpenSSH's ControlMaster. When a line starting with `channel <N>: open failed:` appears in the session's output, a banner says that completions seem not to be working.

`ssh` prints that line when the host refuses a further channel on the connection. One reason is `MaxSessions` in the host's `sshd_config`, which limits the sessions open on one network connection.

- Use the SSH extension on the host, which does this work there: Install SSH extension in Settings > Warpify. See [SSH extension](ssh.md#ssh-extension).
- If the host is yours and the text after `open failed:` points to the session limit, raise `MaxSessions` in its `sshd_config`.

<a id="notifications"></a>

## Notifications do not arrive

[Notifications](terminal.md#notifications) says when ZapNG sends one. When none arrives:

- Check that Receive desktop notifications from ZapNG is on in Settings > Features, with the kind of notification you expect.
- A notification is sent only while you are away from ZapNG's window.
- On macOS, allow them for ZapNG in System Settings > Notifications, and check that no Focus mode silences them. A banner or a toast says when ZapNG was denied permission.
- On Linux, ZapNG hands notifications to the desktop's notification service over D-Bus. A bare window manager needs a notification daemon such as dunst or mako.

To test, run `sleep <SECONDS>; true` with a time above your threshold and switch to another app.

<a id="xwayland"></a>

## ZapNG runs under Xwayland after a crash

On Linux, when ZapNG crashes while starting under Wayland, the next start uses Xwayland instead, and a banner says so. Under Xwayland, text can look blurry with fractional scaling.

To go back, turn Use Wayland for window management on in Settings > Features and restart ZapNG. If it crashes again, open an issue with the logs, and stay on Xwayland meanwhile.
