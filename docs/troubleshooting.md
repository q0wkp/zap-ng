# Troubleshooting

<p align="right">
    <strong>English</strong> | <a href="./troubleshooting.zh-CN.md">中文</a>
</p>

If none of this helps, [open an issue](https://github.com/q0wkp/zap-ng/issues/new/choose) and attach the log file.

<a id="slow-shell-startup"></a>

## The shell takes a long time to start

ZapNG waits for the shell to run its startup files before it shows the first prompt. When that takes long, a banner says that the shell is taking a while to start, and Show initialization block shows what the startup files have printed so far.

- Look at that output for a command that waits for input or for the network.
- To find the line yourself, you can start the shell with an empty startup file to see whether the delay comes from it, and then put its lines back half at a time.
- Prompt plugins that draw the prompt themselves can keep ZapNG from recognizing it. oh-my-zsh, Starship and Powerlevel10k work; the Pure prompt is not supported.

The banner Your shell configuration is incompatible with ZapNG leads here too: it appears when the shell's startup files set the shell up in a way ZapNG's integration cannot work with. ZapNG does not name the line; you can look for it the same way, by putting the startup file back half at a time.

<a id="shell-exited"></a>

## The shell exited prematurely

The banner Shell process exited prematurely! means that the shell ended while it was starting and being Warpified. The block under it shows what the shell and ZapNG's startup script printed, which usually names the cause.

- A line of your startup file that fails or calls `exit`: run the shell in another terminal to see the same error, and correct the file.
- A shell that is not installed where the setting points: check Settings > Features > Default shell for new sessions.

File issue in the banner opens ZapNG's issue form; include the block's output.

<a id="ssh-completions"></a>

## Completions fail in an SSH session

In an SSH session without the SSH extension, ZapNG runs the commands behind completions and similar features over the session's own connection, which it shares through OpenSSH's ControlMaster. When a line starting with `channel <N>: open failed:` appears in the session's output, ZapNG takes that shared connection for broken and shows a banner saying that completions seem not to be working and that enabling the SSH extension may resolve it.

`channel <N>: open failed` is what `ssh` prints when the host refuses a further channel on a connection. One documented reason is `MaxSessions` in the host's `sshd_config`, which limits the sessions open on one network connection; the sessions multiplexed over a ControlMaster share one such connection.

- Turn the SSH extension on for the host (Settings > Warpify), as the banner suggests; it does this work on the host instead. See [SSH extension](ssh.md#ssh-extension).
- If the host is yours and the text after `open failed:` points to the session limit, you may want to raise `MaxSessions` in its `sshd_config`.

<a id="notifications"></a>

## Notifications do not arrive

[Notifications](terminal.md#notifications) says when ZapNG sends one. When none arrives:

- Check that Receive desktop notifications from ZapNG is on in Settings > Features, with the kind of notification you expect.
- A notification is sent only while you are away from ZapNG's window.
- On macOS, allow them for ZapNG in System Settings > Notifications, and check that no Focus mode silences them. When ZapNG was denied permission, it says so in a banner or a toast; grant it there and send a test by running `sleep <SECONDS>; true` with a time above your threshold and switching to another app.
- On Linux, ZapNG hands notifications to the desktop's notification service over D-Bus. A desktop without such a service (a bare window manager) needs a notification daemon such as dunst or mako.

<a id="xwayland"></a>

## ZapNG runs under Xwayland after a crash

On Linux, when ZapNG crashes while starting under Wayland, the next start uses Xwayland instead, and a banner says so. Under Xwayland, text can look blurry with fractional scaling.

To go back, turn Use Wayland for window management on in Settings > Features and restart ZapNG. If it crashes again, please open an issue with the log file, and stay on Xwayland meanwhile.
