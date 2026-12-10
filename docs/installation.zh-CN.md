# 安装

<p align="right">
    <a href="./installation.md">English</a> | <strong>中文</strong>
</p>

## 支持的系统

发布版本面向：

- Linux：x86_64
- macOS：aarch64 和 x86_64

没有 Windows 版，原因见[关于项目](project.zh-CN.md#windows)。

## 下载

所有版本都在 [releases 页面](https://github.com/q0wkp/zap-ng/releases)。发布文件的名字是 `zap-ng-<VERSION>-<SYSTEM>`，其中 `<SYSTEM>` 是 `macos-aarch64`、`macos-x86_64` 或 `linux-x86_64`：

| 系统 | 文件 | 安装方法 |
|------|------|----------|
| macOS | Apple 芯片用 `zap-ng-<VERSION>-macos-aarch64.dmg`，Intel Mac 用 `zap-ng-<VERSION>-macos-x86_64.dmg` | 打开 DMG，把 ZapNG 拖进“应用程序” |
| Linux | `zap-ng-<VERSION>-linux-x86_64.AppImage` | 给文件加上可执行权限（`chmod +x <FILE>`）后运行 |
| Linux，使用包管理器 | 该版本的 `.deb`、`.rpm` 或 `.pkg.tar.zst` 包 | 用 `apt`、`dnf` 或 `pacman` 安装 |

`.tar.gz` 文件里是 `zap-ng` 程序和它的资源文件，不带外面的应用包。每个文件旁边都有它的 SHA-256（`<FILE>.sha256`）和这个 SHA-256 的 OpenPGP 签名（`<FILE>.sha256.asc`）。

<a id="updating"></a>

## 更新

ZapNG 从自己的 GitHub release 更新自己：在原处替换已安装的应用或 AppImage，然后启动新版本。DMG 或 AppImage 的 SHA-256 带有该 release 的 OpenPGP 签名，并且签名出自构建 ZapNG 时内置的那把密钥，ZapNG 才会安装它；在 macOS 上，如果 ZapNG 无权写入自己所在的文件夹，它会打开 DMG，由你来安装。通过包管理器安装的 ZapNG 由包管理器更新。设置里的“关于”页面还可以安装你自己选的更新文件，也就是你电脑上或某个 http(s) 地址上的 DMG 或 AppImage。它旁边有 `.sha256` 和 `.sha256.asc` 文件时，ZapNG 照同样的办法校验；没有时 ZapNG 会提醒你，只有你确认后才安装。

ZapNG 提示“有新版本可用，但 ZapNG 无法执行更新”时，请手动安装新版本：从 releases 页面下载对应的文件，照上面的办法装在现有版本之上。你的设置和数据都留在原处。

## macOS 上的文件关联

在 macOS 上，ZapNG 只声明可以打开文件夹、shell 脚本和可执行文件，不声明任何文本或源代码文件。如果你的 Mac 用 ZapNG 打开这类文件（yaml、json、Markdown、源代码），下面的命令会把它们交还给编辑器。它按顺序在 VSCodium、Visual Studio Code、Cursor、Zed、Sublime Text、BBEdit 和 TextEdit 里选第一个已安装的，也可以在 `bash -s --` 之后用 `--to <BUNDLE_ID>` 指定一个：

```sh
curl -fsSL https://raw.githubusercontent.com/q0wkp/zap-ng/main/script/macos/reset_file_associations | bash
```
