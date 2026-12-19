# Installation

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/installation.md">中文</a>
</p>

## Systems

ZapNG is built for Linux on x86_64 (Ubuntu 22.04, Debian 12 and later systems) and for macOS on Apple silicon and Intel.

There is no Windows version; [The project](project.md#windows) says why.

## Download

Download the file for your system from the [releases page](https://github.com/q0wkp/zap-ng/releases). `<VERSION>` is the release's tag without its `v`.

| System | File | To install |
|--------|------|------------|
| macOS, Apple silicon | `zap-ng-<VERSION>-macos-aarch64.dmg` | Open the DMG and drag ZapNG into Applications |
| macOS, Intel | `zap-ng-<VERSION>-macos-x86_64.dmg` | Open the DMG and drag ZapNG into Applications |
| Linux | `zap-ng-<VERSION>-linux-x86_64.AppImage` | `chmod +x <FILE>`, then run the file |
| Debian, Ubuntu | `zap-ng_<VERSION>_amd64.deb` | `sudo apt install ./<FILE>` |
| Fedora | `zap-ng-<VERSION>-1.x86_64.rpm` | `sudo dnf install ./<FILE>` |
| Arch Linux | `zap-ng-<VERSION>-1-x86_64.pkg.tar.zst` | `sudo pacman -U <FILE>` |

The macOS app is signed and notarized by Apple at present. The certificate is renewed by the year and may lapse: a release made without it is refused by macOS on the first start, until you allow it under System Settings > Privacy & Security.

The `zap-ng-ssh-extension-<VERSION>-<SYSTEM>.tar.gz` files are not for you to install: they are ZapNG SSH Extension, which ZapNG installs on SSH hosts itself; see [SSH](ssh.md).

Each DMG, AppImage and `.tar.gz` has its SHA-256 beside it (`<FILE>.sha256`) and the OpenPGP signature of that SHA-256 (`<FILE>.sha256.asc`). To check a download against its SHA-256 (on macOS, `shasum -a 256 -c`):

```sh
sha256sum -c <FILE>.sha256
```

<a id="updating"></a>

## Updating

ZapNG checks its GitHub releases in the background, downloads a new version and offers to install it. Settings > About > Automatic updates turns the background check off.

| Installed from | Installing the update |
|----------------|-----------------------|
| DMG | Replaces the app where it stands and restarts. Where ZapNG may not write its own folder, it opens the DMG for you to drag ZapNG into Applications. |
| AppImage | Replaces the AppImage file where it stands and restarts. |
| Package manager | ZapNG shows the command that installs the update. For pacman's `[q0wkp]` repository, Pacstall and Homebrew it runs that command in a new tab. |

A downloaded DMG or AppImage is installed only when its SHA-256 carries the release's OpenPGP signature.

Settings > About > Install an update from a file or an address installs a DMG or AppImage on your computer or at an http(s) address. Without its `.sha256` and `.sha256.asc` files beside it, ZapNG warns you and installs it only if you confirm.

When ZapNG says "A new version is available but ZapNG is unable to perform the update", install the new file as above, over the version you have. Your settings and data stay where they are.

## File associations on macOS

ZapNG offers to open folders, shell scripts and executables only. If your Mac opens text or source files with ZapNG, this command hands them to an editor. It takes the first installed of VSCodium, Visual Studio Code, Cursor, Zed, Sublime Text, BBEdit and TextEdit:

```sh
curl -fsSL https://raw.githubusercontent.com/q0wkp/zap-ng/main/script/macos/reset_file_associations | bash
```

To name the editor by its bundle identifier, such as `com.apple.TextEdit`:

```sh
curl -fsSL https://raw.githubusercontent.com/q0wkp/zap-ng/main/script/macos/reset_file_associations | bash -s -- --to <BUNDLE_ID>
```

`--dry-run` in place of `--to <BUNDLE_ID>` prints what would change and changes nothing.
