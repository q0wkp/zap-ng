# Installation

<p align="right">
    <strong>English</strong> | <a href="./installation.zh-CN.md">中文</a>
</p>

## Systems

Releases are built for:

- Linux: x86_64
- macOS: aarch64 and x86_64

There is no Windows version; [The project](project.md#windows) says why.

## Download

Every release is on the [releases page](https://github.com/q0wkp/zap-ng/releases). A release file is named `zap-ng-<VERSION>-<SYSTEM>`, where `<SYSTEM>` is `macos-aarch64`, `macos-x86_64` or `linux-x86_64`:

| System | File | To install |
|--------|------|------------|
| macOS | `zap-ng-<VERSION>-macos-aarch64.dmg` on Apple silicon, `zap-ng-<VERSION>-macos-x86_64.dmg` on an Intel Mac | Open the DMG and drag ZapNG into Applications |
| Linux | `zap-ng-<VERSION>-linux-x86_64.AppImage` | Make the file executable (`chmod +x <FILE>`) and run it |
| Linux, with a package manager | The `.deb`, `.rpm` or `.pkg.tar.zst` package of the release | Install it with `apt`, `dnf` or `pacman` |

The `.tar.gz` files hold the `zap-ng` program with its resources, without the app around it. Beside each file, the release has its SHA-256 (`<FILE>.sha256`) and the OpenPGP signature of that SHA-256 (`<FILE>.sha256.asc`).

<a id="updating"></a>

## Updating

ZapNG updates itself from its GitHub releases, replacing the installed app or AppImage where it stands and starting the new version. A DMG or AppImage is installed only when its SHA-256 carries the release's OpenPGP signature, by the key ZapNG was built with; where ZapNG may not write its own folder on macOS, it opens the DMG for you to install instead. Installs from a package manager are updated by that package manager. The About page in the settings also installs an update you pick, a DMG or AppImage on your computer or at an http(s) address: it is checked the same way when its `.sha256` and `.sha256.asc` files lie next to it, and otherwise ZapNG warns you and installs it only if you confirm.

When ZapNG says that a new version is available and that it is unable to perform the update, install the new version by hand: download its file from the releases page and install it as above, over the version you have. Your settings and data stay where they are.

## File associations on macOS

On macOS, ZapNG offers to open folders, shell scripts and executables, and claims no text or source files. If your
Mac opens such files (yaml, json, Markdown, source code) with ZapNG, this hands them back to an editor, the first
installed of VSCodium, Visual Studio Code, Cursor, Zed, Sublime Text, BBEdit and TextEdit, or the one you name with
`--to <BUNDLE_ID>` after `bash -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/q0wkp/zap-ng/main/script/macos/reset_file_associations | bash
```
