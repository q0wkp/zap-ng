# 关于项目

<p align="right">
    <a href="./project.md">English</a> | <strong>中文</strong>
</p>

## ZapNG 的来历

ZapNG 最初是我自己构建的 [zerx-lab/zap](https://github.com/zerx-lab/zap)，也就是原版 Zap：一个不依赖 Warp 云服务的 Warp 分支。原作者在 2026-11-17 归档了那个仓库，此后本项目独立开发；2026-11-19 之前它叫 Zap。

ZapNG 的目标是成为 Warp 的超集（Zap 有意移除的 Warp 功能除外）：它新增的东西在设置和代码上都与 Warp 原有的部分分开，以便继续吸收 Warp 的修复。

## 来自 Warp 的修复

Zap 分支之后 Warp 做的修复会被移植过来，列在 [CHANGES.tsv](../CHANGES.tsv) 里。

## 相对原版 Zap 的改动

[CHANGES.tsv](../CHANGES.tsv) 列出了本项目自 [zerx-lab/zap](https://github.com/zerx-lab/zap) 归档以来的改动，每行一项功能，附带对应的提交和 pull request。取自其他项目的改动（Warp 的修复，其中大部分是 [grizmin/zap](https://github.com/grizmin/zap) 适配到 Zap 上的版本）注明了作者、来源和协议，在此致谢。

<a id="windows"></a>

## Windows

有意不支持 Windows，因为我不在 Windows 上使用 ZapNG。如果你想恢复 Windows 支持，欢迎另开一个 fork 来做：
[WINDOWS_REMOVAL.csv](../WINDOWS_REMOVAL.csv) 列出了移除 Windows 代码的提交和 pull request，以及每个文件在该提交里改动的位置，也许能帮上忙。
位置是该提交 diff 中的 hunk（`-<行号>,<行数> +<行号>,<行数>`，与 `git show <commit> -- <file>` 的输出一致）；如果位置指的是另一个提交，Note 一列会注明。
