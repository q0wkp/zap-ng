# Drive

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/drive.md">中文</a>
</p>

Drive holds what you keep and reuse: workflows (commands with named arguments), notebooks, environment variables, AI rules and profiles, MCP servers, and the folders that order them.

It is the panel on the left of the window; the switch in Settings > ZapNG Drive turns it on or off.

Drive is stored on your computer. [Drive sync](drive-sync.md) keeps it the same on several devices, through storage you own.

<a id="import"></a>

## Importing files

Import, in Drive's menu, takes files and folders from your computer into Drive: click Choose files... and pick them. A folder is imported with its subfolders, and a folder holding nothing that can be imported is left out.

| File | Becomes |
|------|---------|
| Markdown (`.md`, `.markdown`) | A notebook with the file's text |
| YAML (`.yaml`, `.yml`) | A workflow; a file with several YAML documents becomes one workflow for each |

Other files are skipped. A workflow file names the workflow, its command and its arguments:

```yaml
name: <Workflow name>
command: <COMMAND> {{<ARGUMENT>}}
description: <What the workflow does>
arguments:
  - name: <ARGUMENT>
    description: <What the argument is>
    default_value: <VALUE>
```

Only `name` and `command` are required. A file that cannot be read as a workflow is listed with the parser's message.
