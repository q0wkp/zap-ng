# The project

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/project.md">中文</a>
</p>

## Changes from the original Zap

[CHANGELOG.tsv](../CHANGELOG.tsv) lists how ZapNG differs from [zerx-lab/zap](https://github.com/zerx-lab/zap) as it was
archived, one feature per row, with its commits and pull requests. The fixes Warp made after the fork are ported and
listed there too.

Changes taken from other projects (Warp's fixes, some of them as [grizmin/zap](https://github.com/grizmin/zap) adapted
them to Zap) name their authors, their source and their license, with thanks.

<a id="windows"></a>

## Windows

Windows is intentionally not supported, since I don't use ZapNG on Windows. You are welcome to bring it back in a fork
of your own.

[WINDOWS_REMOVAL.csv](../WINDOWS_REMOVAL.csv) may help: it lists the commits and pull requests that removed Windows
code, or left it out of a change taken from another project.

For each file it gives the hunks of the commit's diff (`-<line>,<count> +<line>,<count>`, as
`git show <commit> -- <file>` prints them). The Note column says where the hunks refer to another commit.
