# The project

<p align="right">
    <strong>English</strong> | <a href="./project.zh-CN.md">中文</a>
</p>

## Where ZapNG comes from

ZapNG began as my own build of [zerx-lab/zap](https://github.com/zerx-lab/zap), the original Zap, a fork of Warp that works without Warp's cloud services. Its author archived that repository on 2026-11-17, and since then this project is developed independently; it was named Zap until 2026-11-19.

ZapNG aims to be a superset of Warp, apart from the Warp features Zap removed on purpose: what it adds is kept apart from what Warp has, in settings and in code, so that Warp's fixes can still be taken.

## Fixes from Warp

fixes Warp made after ZapNG forked from it are ported; [CHANGES.tsv](../CHANGES.tsv) lists them.

## Changes from the original Zap

[CHANGES.tsv](../CHANGES.tsv) lists what this project changed since [zerx-lab/zap](https://github.com/zerx-lab/zap) as
it was archived, one feature per row, with the commits and pull requests that carry it. Changes taken from other
projects (Warp's fixes, most of them as [grizmin/zap](https://github.com/grizmin/zap) adapted them to Zap) name their
authors, where they come from and their license, with thanks.

<a id="windows"></a>

## Windows

Windows is intentionally not supported, since I don't use ZapNG on Windows. If you want Windows support back, you
are welcome to do it in a fork of your own: [WINDOWS_REMOVAL.csv](../WINDOWS_REMOVAL.csv) lists the commits and pull
requests that removed the Windows code and, for each file, where the commit changed it, which you may find helpful.
The places are the hunks of the commit's diff (`-<line>,<count> +<line>,<count>`, as `git show <commit> -- <file>`
prints them); the Note column says when they refer to another commit.
