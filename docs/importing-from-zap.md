# Importing from Zap

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/importing-from-zap.md">中文</a>
</p>

When it starts, ZapNG looks for a Zap install and asks whether to import it. Import and Restart imports it, Later asks again on the next start, and ticking Don't show again turns the question off.

To be asked at any time, click Import… under the plugin Zap Upgrade Assistant in Settings > Plugins.

The import replaces the settings and data ZapNG already has, so run it in a ZapNG that has not been used yet.

## What is imported

| From Zap | Where it goes |
|----------|---------------|
| Settings | ZapNG's `settings.toml`; the settings only ZapNG has go to `zap-ng.toml` |
| Files, history and data | ZapNG's directories, listed below |
| Secrets in the system keychain, those of the SSH manager's servers included | ZapNG's keychain entry |

| Zap's directory | ZapNG's directory |
|-----------------|-------------------|
| `~/.zap` | `~/.zap-ng` |
| `~/.config/zap` (Linux) | `~/.config/zap-ng` |
| `~/.local/share/zap` (Linux) | `~/.local/share/zap-ng` |
| `~/.local/state/zap` (Linux) | `~/.local/state/zap-ng` |
| `~/Library/Application Support/dev.zap.Zap` (macOS) | `~/Library/Application Support/dev.q0wkp.zapng` |

On macOS, the settings Zap kept in the system preferences are not imported.

Zap's own files are neither changed nor removed. After the import, ZapNG shows the `rm -rf` command that removes Zap's directories, for you to run yourself.

## Zap's cloud sync

Zap synced to a gist described as `ZAP_CONFIG`, and ZapNG looks for one described as `ZAP_NG_CONFIG`. Where Zap had its sync set up, the question therefore offers three ways to import:

| Button | What becomes of the gist |
|--------|--------------------------|
| Import, Copy the Synced Gist | ZapNG gets a copy of its own; Zap's sync keeps working |
| Import, Rename the Synced Gist | The gist becomes ZapNG's, and Zap cannot find it |
| Import Without the Sync | It stays Zap's; the sync's tokens are not imported |

Ticking Don't show again before clicking one of the three keeps that answer: later imports use it without asking. It is kept as `zap_import.synced_gist` in `zap-ng.toml` (`ask`, `copy`, `rename` or `leave`).

## Importing Zap's settings again

After an import, ZapNG asks at startup whether to import Zap's settings again when Zap's `settings.toml` was modified later than the import.

Import the Settings and Restart replaces ZapNG's `settings.toml` with Zap's and copies nothing else; Skip This Change waits for Zap's next change.

## Turning the questions off

Each question has a switch under the plugin in Settings > Plugins; ticking Don't show again in a question turns its switch off. Turning the plugin itself off ends both questions and the import; it still converts configuration of earlier ZapNG versions on start.

| Switch | Question |
|--------|----------|
| Ask at startup whether to import Zap | Whether to import a Zap install |
| Ask at startup whether to import Zap's settings again | Whether to import Zap's changed settings |
