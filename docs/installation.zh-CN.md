# 安装

<p align="right">
    <a href="./installation.md">English</a> | <strong>中文</strong>
</p>

## 支持的系统

ZapNG 提供 x86_64 的 Linux 版（Ubuntu 22.04、Debian 12 及更新的系统）和 macOS 版（Apple 芯片和 Intel）。

没有 Windows 版，原因见[关于项目](project.zh-CN.md#windows)。

## 下载

从 [releases 页面](https://github.com/q0wkp/zap-ng/releases)下载对应系统的文件。`<VERSION>` 是版本的 tag 去掉开头的 `v`。

| 系统 | 文件 | 安装方法 |
|------|------|----------|
| macOS，Apple 芯片 | `zap-ng-<VERSION>-macos-aarch64.dmg` | 打开 DMG，把 ZapNG 拖进“应用程序” |
| macOS，Intel | `zap-ng-<VERSION>-macos-x86_64.dmg` | 打开 DMG，把 ZapNG 拖进“应用程序” |
| Linux | `zap-ng-<VERSION>-linux-x86_64.AppImage` | `chmod +x <FILE>`，然后运行这个文件 |
| Debian、Ubuntu | `zap-ng_<VERSION>_amd64.deb` | `sudo apt install ./<FILE>` |
| Fedora | `zap-ng-<VERSION>-1.x86_64.rpm` | `sudo dnf install ./<FILE>` |
| Arch Linux | `zap-ng-<VERSION>-1-x86_64.pkg.tar.zst` | `sudo pacman -U <FILE>` |

macOS 版目前带有签名，并经过 Apple 公证。签名证书按年续费，将来不一定续。没有签名的版本第一次启动时会被 macOS 拒绝，要先在“系统设置 > 隐私与安全性”里允许。

`zap-ng-ssh-extension-<VERSION>-<SYSTEM>.tar.gz` 不用你下载安装，它们是 ZapNG SSH Extension，由 ZapNG 自己安装到 SSH 主机上，见 [SSH](ssh.zh-CN.md)。

每个 DMG、AppImage 和 `.tar.gz` 旁边都有它的 SHA-256（`<FILE>.sha256`）和这个 SHA-256 的 OpenPGP 签名（`<FILE>.sha256.asc`）。下面的命令用 SHA-256 校验下载的文件，在 macOS 上把 `sha256sum -c` 换成 `shasum -a 256 -c`。

```sh
sha256sum -c <FILE>.sha256
```

<a id="updating"></a>

## 更新

ZapNG 在后台检查自己的 GitHub release，有新版本就下载下来，并提示你安装。“设置 > 关于 > 自动检查更新”可以关掉后台检查。

| 安装来源 | 更新怎样安装 |
|----------|--------------|
| DMG | 在原处替换应用，然后重启。ZapNG 无权写入自己所在的文件夹时，它会打开 DMG，由你把 ZapNG 拖进“应用程序”。 |
| AppImage | 在原处替换 AppImage 文件，然后重启。 |
| 包管理器 | ZapNG 给出安装更新的命令。用 pacman 的 `[q0wkp]` 仓库、Pacstall 或 Homebrew 安装的，ZapNG 会在新标签页里运行这条命令。 |

下载的 DMG 或 AppImage，只有 SHA-256 带着该 release 的 OpenPGP 签名时才会被安装。

“设置 > 关于 > 从文件或地址安装更新”可以安装你电脑上或某个 http(s) 地址上的 DMG 或 AppImage。它旁边没有 `.sha256` 和 `.sha256.asc` 文件时，ZapNG 会提醒你，你确认后才安装。

ZapNG 提示“有新版本可用，但 ZapNG 无法执行更新。”时，请照上面的办法把新版本的文件装在现有版本之上。你的设置和数据都留在原处。

## macOS 上的文件关联

ZapNG 只声明可以打开文件夹、shell 脚本和可执行文件。如果你的 Mac 用 ZapNG 打开文本或源代码文件，下面的命令会把它们交给编辑器。

编辑器按顺序取 VSCodium、Visual Studio Code、Cursor、Zed、Sublime Text、BBEdit、TextEdit 里第一个已安装的。

```sh
curl -fsSL https://raw.githubusercontent.com/q0wkp/zap-ng/main/script/macos/reset_file_associations | bash
```

也可以用 bundle identifier 指定编辑器，例如 `com.apple.TextEdit`。

```sh
curl -fsSL https://raw.githubusercontent.com/q0wkp/zap-ng/main/script/macos/reset_file_associations | bash -s -- --to <BUNDLE_ID>
```

把 `--to <BUNDLE_ID>` 换成 `--dry-run`，命令只列出会改动什么，不做任何改动。
