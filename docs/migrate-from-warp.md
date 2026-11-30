# Migrating settings to ZapNG

[简体中文](./migrate-from-warp.zh-CN.md) · [日本語](./migrate-from-warp.ja.md)

This guide is for people who want to bring **settings-style configuration**
(custom keybindings, themes, workflows, MCP config, etc.) into ZapNG from a
previous install.

The source install is **upstream [Warp](https://github.com/warpdotdev/warp)**,
the project ZapNG is forked from.

This guide deliberately does **not** cover command history, the SQLite
database, Drive objects, or any credentials. Those live in stores that are
either machine-bound (Keychain / libsecret) or schema-coupled and are
not safe to copy across forks.

---

## How on-disk state is laid out

ZapNG (and upstream Warp before it) splits its on-disk state into
**three categories of directory**:

- **config** — `settings.toml`, `keybindings.yaml`
- **data** — `themes/`, `workflows/`, `launch_configurations/`, `tab_configs/`
- **home dotfile** — `.mcp.json`, `skills/`

On macOS all three categories coincide under a single home dotfile directory
(`~/.warp/` or `~/.zap-ng/`). On Linux they live in
**three different places** following XDG conventions. The migration scripts
below take care of placing each file in the correct destination per platform.

### ZapNG destination paths

| Category | macOS | Linux |
|---|---|---|
| config | `~/.zap-ng/` | `${XDG_CONFIG_HOME:-~/.config}/zap-ng/` |
| data | `~/.zap-ng/` | `${XDG_DATA_HOME:-~/.local/share}/zap-ng/` |
| home dotfile | `~/.zap-ng/` | `~/.zap-ng/` |

### Upstream Warp source paths

| Category | macOS | Linux |
|---|---|---|
| config | `~/.warp/` | `${XDG_CONFIG_HOME:-~/.config}/warp-terminal/` |
| data | `~/.warp/` | `${XDG_DATA_HOME:-~/.local/share}/warp-terminal/` |
| home dotfile | `~/.warp/` | `~/.warp/` |

> The Linux directory name `warp-terminal` matches the Linux package name
> (e.g. `/opt/warpdotdev/warp-terminal/` on Debian/Ubuntu).

---

## From upstream Warp

Upstream Warp is a separate product with its own on-disk identity (see the
"Upstream Warp source paths" table above). ZapNG is built with channel `Oss`,
which gives it its own app ID (`dev.q0wkp.zapng`) and its own per-platform layout.
The two installations cannot see each other's files, which is also what keeps
your Warp account / cloud state out of ZapNG.

The text-format files listed below have stable, compatible schemas, so copying
them across is safe. **Other state is not** — Warp evolves independently of
ZapNG, and binary / private stores can be tied to Warp's auth and bundle
identity.

### What to copy

Same eight items as above:

| File or folder | Category | What it controls |
|---|---|---|
| `settings.toml` | config | Public settings (the TOML-backed settings file). |
| `keybindings.yaml` | config | Custom keybindings. |
| `themes/` | data | Custom themes. |
| `workflows/` | data | Custom workflows. |
| `launch_configurations/` | data | Launch configurations. |
| `tab_configs/` | data | Tab configurations. |
| `.mcp.json` | home dotfile | MCP server configuration. |
| `skills/` | home dotfile | Agent skills. |

### What **not** to copy

- **`user_preferences.json`** — a private store under
  `~/Library/Application Support/dev.warp.Warp/` (macOS) or the equivalent
  state directory on Linux. Mixes user preferences with auth tokens,
  machine-bound IDs and cached cloud state. Copying it can leak identity and
  confuse ZapNG's auth state. ZapNG defaults are already privacy-friendly.
- **`warp.sqlite`** (and its `-wal` / `-shm` sidecars) — schema is coupled
  to upstream Warp and not guaranteed to be compatible with ZapNG's migrations.
- **Keychain / libsecret entries** — bound to the Warp bundle /
  service name, useless to ZapNG.

### Steps

> Quit both Warp and ZapNG before copying.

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

Your original Warp data is never touched — Warp itself keeps working.

---

## Verifying

Start ZapNG. You should see your custom themes in the theme picker, your
keybindings in the keybinding editor, and your workflows in the workflow
launcher. Settings UI values should reflect what was in `settings.toml`.

If something looks off, the offending file is one of the eight above — open
it in a text editor, or just delete it and let ZapNG fall back to defaults.

## Rolling back

Nothing in this guide is destructive: every file copied is something ZapNG will
recreate from defaults on next launch. To undo everything:

```sh
# macOS
rm -rf ~/.zap-ng
```

```sh
# Linux
rm -rf "${XDG_CONFIG_HOME:-$HOME/.config}/zap-ng"
rm -rf "${XDG_DATA_HOME:-$HOME/.local/share}/zap-ng"
rm -rf "$HOME/.zap-ng"
```

The Warp source directories are never touched by this guide.
