# Migrating from Warp

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/migrate-from-warp.md">中文</a>
</p>

ZapNG reads Warp's settings, key bindings, themes, workflows, launch
configurations, tab configs, MCP servers and skills from files of the same
names in directories of its own. Quit Warp and ZapNG, then copy them over.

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

The scripts skip an item ZapNG already has: to take Warp's instead, delete
ZapNG's first. Warp's own files are not changed.

## Where the files are

On macOS everything is in `~/.warp/` for Warp and in `~/.zap-ng/` for ZapNG.
On Linux:

| Files | Warp | ZapNG |
|---|---|---|
| `settings.toml`, `keybindings.yaml` | `${XDG_CONFIG_HOME:-~/.config}/warp-terminal/` | `${XDG_CONFIG_HOME:-~/.config}/zap-ng/` |
| `themes/`, `workflows/`, `launch_configurations/`, `tab_configs/` | `${XDG_DATA_HOME:-~/.local/share}/warp-terminal/` | `${XDG_DATA_HOME:-~/.local/share}/zap-ng/` |
| `.mcp.json`, `skills/` | `~/.warp/` | `~/.zap-ng/` |

## What stays with Warp

Do not copy the rest by hand: the database `warp.sqlite` (command history and
window state), `user_preferences.json` on Linux, and Warp's entries in the
system keychain belong to Warp's account and database format. Warp Drive
objects are not migrated either.

## Undoing

Quit ZapNG and delete the copied items; ZapNG then uses its defaults. These
commands also delete items of the same names that ZapNG had before the copy.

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
