# Drive sync

<p align="right">
    <strong>English</strong> | <a href="./zh_CN/drive-sync.md">中文</a>
</p>

Drive sync keeps [Drive](drive.md) (workflows, notebooks, folders, environment variables, AI rules and profiles, MCP
servers, synced settings) the same on several devices, through storage you own. Everything is encrypted on your device
before it leaves it. Sync is off until you turn it on.

## Turning it on

1. Open Settings > Cloud Sync and go to Drive sync.
2. Choose the Storage and fill in its fields, listed under [Storage](#storage).
3. Enter a Sync passphrase.
4. Click Test connection, then switch on Sync ZapNG Drive.

Every other device gets the same storage settings and the same passphrase. Objects made while sync was off are uploaded
when it is turned on; turning it off leaves every object on the device.

The secrets and the passphrase are kept in the system keychain; the other fields are stored under `sync.drive` in
`zap-ng.toml`.

## Storage

| Storage | Fields | Notes |
|---|---|---|
| S3 (or S3-compatible), the default | Endpoint, Region, Bucket, Prefix, Path-style addressing, Access key id, Secret access key | The access key must be allowed to read and write the bucket. Prefix is a folder inside the bucket and may stay empty. Region is `auto` for Cloudflare R2. MinIO and many self-hosted services need Path-style addressing. |
| WebDAV | Folder URL, User name, Password | The URL is that of a folder for ZapNG alone. |
| Gist | Gist platform (GitHub or Gitee), Gist token | The token needs the gist scope. The gist is read and written whole, so it suits small Drives. It is a secret gist described as `ZapNG Drive (encrypted)`, apart from the gist that syncs SSH profiles. |

## Encryption

Everything is encrypted with AES-256-GCM. The key is derived from the sync passphrase with PBKDF2-HMAC-SHA256
(600,000 iterations) and a random salt. Neither the passphrase nor the key is stored with the data.

Losing the passphrase loses the synced copy; your devices keep their own.

## What the storage holds

| Key | Content |
|---|---|
| `keyinfo.json` | The salt, the iteration count and a check value for the passphrase, unencrypted |
| `objects/<uid>.json` | One Drive object, encrypted; `<uid>` is a random id |
| `unique/<hash>.json` | Which object holds a synced setting of a given name, encrypted |
| `ssh/profiles.json` | The [SSH profiles](ssh.md#where-profiles-are-stored) with their secrets and host memories, encrypted; there only when they are synced to the Drive storage |

## How devices stay in step

- Each device loads the other devices' changes every 30 seconds.
- An edit made from a version another device has since replaced is refused, and Drive shows it as a conflict.
- On a server that ignores a write's condition (rclone 1.76.0 over WebDAV; MinIO 2025-10-15 on a delete), the later
  of two simultaneous writes to one object can win unseen.

## When the storage cannot be opened

- The storage is unreachable at startup: ZapNG says so once and keeps trying in the background, with a pause that
  grows from 15 seconds to 10 minutes.
- The passphrase is wrong or the credentials are refused: ZapNG reports it. Correct the settings, then switch Sync
  ZapNG Drive off and on.

## Limits

- Drive has no sharing: no guests, no link sharing, no team drives.
- How often an object was run stays on each device.
