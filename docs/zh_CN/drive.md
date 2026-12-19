# Drive

<p align="right">
    <a href="../drive.md">English</a> | <strong>中文</strong>
</p>

Drive 存放你要反复用的东西，包括工作流（带命名参数的命令）、笔记本、环境变量、AI 规则和 profile、MCP 服务器，以及整理它们的文件夹。

它是窗口左侧的面板，用“设置 > ZapNG Drive”里的开关打开或关闭。

Drive 保存在你的电脑上。[Drive 同步](drive-sync.md)通过你自己的存储让几台设备上的 Drive 保持一致。

<a id="import"></a>

## 导入文件

Drive 菜单里的“导入”把你电脑上的文件和文件夹导入 Drive，点“选择文件...”选出它们即可。文件夹会连同子文件夹一起导入，里面没有任何可导入内容的文件夹会被略过。

| 文件 | 导入后成为 |
|------|------------|
| Markdown（`.md`、`.markdown`） | 一个笔记本，内容是文件里的文字 |
| YAML（`.yaml`、`.yml`） | 一个工作流；包含多个 YAML 文档的文件，每个文档成为一个工作流 |

其他文件会被跳过。工作流文件写明工作流的名称、命令和参数：

```yaml
name: <Workflow name>
command: <COMMAND> {{<ARGUMENT>}}
description: <What the workflow does>
arguments:
  - name: <ARGUMENT>
    description: <What the argument is>
    default_value: <VALUE>
```

只有 `name` 和 `command` 必须写。无法解析成工作流的文件会连同解析器的报错一起列出来。
