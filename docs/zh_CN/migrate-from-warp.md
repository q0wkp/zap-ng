# 从 Warp 迁移

<p align="right">
    <a href="../migrate-from-warp.md">English</a> | <strong>中文</strong>
</p>

Warp 的设置、快捷键、主题、工作流、启动配置、标签页配置、MCP 服务器和技能，
ZapNG 都从同名的文件里读取，这些文件放在 ZapNG 自己的目录里。先退出 Warp 和
ZapNG，再把它们拷过去。

**macOS**

```sh
mkdir -p "$HOME/.zap-ng"
for f in settings.toml keybindings.yaml themes workflows launch_configurations tab_configs skills .mcp.json; do
  if [ -e "$HOME/.warp/$f" ] && [ ! -e "$HOME/.zap-ng/$f" ]; then
    cp -R "$HOME/.warp/$f" "$HOME/.zap-ng/$f"
  fi
done
```

**Linux**

```sh
src_config="${XDG_CONFIG_HOME:-$HOME/.config}/warp-terminal"
src_data="${XDG_DATA_HOME:-$HOME/.local/share}/warp-terminal"
src_home="$HOME/.warp"

dst_config="${XDG_CONFIG_HOME:-$HOME/.config}/zap-ng"
dst_data="${XDG_DATA_HOME:-$HOME/.local/share}/zap-ng"
dst_home="$HOME/.zap-ng"
mkdir -p "$dst_config" "$dst_data" "$dst_home"

copy() {
  if [ -e "$1/$3" ] && [ ! -e "$2/$3" ]; then
    cp -R "$1/$3" "$2/$3"
  fi
}

copy "$src_config" "$dst_config" settings.toml
copy "$src_config" "$dst_config" keybindings.yaml
copy "$src_data"   "$dst_data"   themes
copy "$src_data"   "$dst_data"   workflows
copy "$src_data"   "$dst_data"   launch_configurations
copy "$src_data"   "$dst_data"   tab_configs
copy "$src_home"   "$dst_home"   .mcp.json
copy "$src_home"   "$dst_home"   skills
```

ZapNG 已经有的项目，脚本会跳过。想改用 Warp 的那一份，就先把 ZapNG 的删掉。
脚本不会改动 Warp 自己的文件。

## 文件的位置

在 macOS 上，Warp 的文件全在 `~/.warp/`，ZapNG 的全在 `~/.zap-ng/`。Linux 上的
位置如下：

| 文件 | Warp | ZapNG |
|---|---|---|
| `settings.toml`、`keybindings.yaml` | `${XDG_CONFIG_HOME:-~/.config}/warp-terminal/` | `${XDG_CONFIG_HOME:-~/.config}/zap-ng/` |
| `themes/`、`workflows/`、`launch_configurations/`、`tab_configs/` | `${XDG_DATA_HOME:-~/.local/share}/warp-terminal/` | `${XDG_DATA_HOME:-~/.local/share}/zap-ng/` |
| `.mcp.json`、`skills/` | `~/.warp/` | `~/.zap-ng/` |

## 留在 Warp 的内容

其余的内容不要手动拷贝。数据库 `warp.sqlite`（命令历史和窗口状态）、Linux 上的
`user_preferences.json` 和 Warp 存在系统钥匙串里的条目，都与 Warp 的账号和数据库
格式绑定。Warp Drive 里的对象也不在迁移之列。

## 撤销

退出 ZapNG，删掉拷过去的项目，ZapNG 就会改用默认值。ZapNG 在拷贝之前就有的
同名项目，也会被下面的命令删掉。

```sh
# macOS
cd "$HOME/.zap-ng" && rm -rf settings.toml keybindings.yaml themes workflows launch_configurations tab_configs skills .mcp.json
```

```sh
# Linux
cd "${XDG_CONFIG_HOME:-$HOME/.config}/zap-ng" && rm -rf settings.toml keybindings.yaml
cd "${XDG_DATA_HOME:-$HOME/.local/share}/zap-ng" && rm -rf themes workflows launch_configurations tab_configs
cd "$HOME/.zap-ng" && rm -rf .mcp.json skills
```
