# 关于项目

<p align="right">
    <a href="../project.md">English</a> | <strong>中文</strong>
</p>

## 相对原版 Zap 的改动

[CHANGELOG.tsv](../../CHANGELOG.tsv) 列出了 ZapNG 与归档时的 [zerx-lab/zap](https://github.com/zerx-lab/zap) 的差别，每行一项功能，附带对应的提交和 pull request。Warp 在分支之后做的修复也会移植过来，同样列在这个文件里。

取自其他项目的改动（Warp 的修复，其中一部分是 [grizmin/zap](https://github.com/grizmin/zap) 适配到 Zap 上的版本）注明了作者、来源和许可证，在此致谢。

<a id="windows"></a>

## Windows

ZapNG 有意不支持 Windows，因为我不在 Windows 上使用它。欢迎你另开一个 fork 把 Windows 支持加回来。

[WINDOWS_REMOVAL.csv](../../WINDOWS_REMOVAL.csv) 也许能帮上忙。它列出了移除 Windows 代码的提交和 pull request，以及从其他项目取改动时略去 Windows 代码的提交。

对每个文件，它给出该提交 diff 中的 hunk（`-<行号>,<行数> +<行号>,<行数>`，与 `git show <commit> -- <file>` 的输出一致）。如果 hunk 指的是另一个提交，Note 一列会注明。
