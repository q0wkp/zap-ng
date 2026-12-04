# Warp Drive sync with your own storage

ZapNG keeps Warp Drive (workflows, notebooks, folders, environment variables, AI rules and profiles, MCP servers,
synced settings) and its sync between devices. Warp syncs Drive through Warp's servers; ZapNG syncs it through
storage you own, encrypted on your device before it leaves it. Sync is off until you turn it on.

## Where the data goes

Choose one of three kinds of storage:

| Storage | Fits | Notes |
|---|---|---|
| S3 or an S3-compatible service (Amazon S3, Cloudflare R2, Backblaze B2, MinIO, ...) | everyone; the default | needs a bucket and an access key that may read and write it |
| WebDAV (Nextcloud, ownCloud, Synology, Apache, rclone, ...) | a server you already run | needs the URL of a folder for ZapNG, a user name and a password |
| A secret GitHub or Gitee gist | small Drives | the gist is read and written whole, so it grows slow as Drive grows |

The gist used for Drive is its own (described as `ZapNG Drive (encrypted)`), apart from the gist that syncs SSH
profiles.

## Encryption

Everything is encrypted with AES-256-GCM before it is written. The key is derived from a sync passphrase you choose,
with PBKDF2-HMAC-SHA256 (600,000 iterations) and a random salt. The salt, the iteration count and a check value are
stored unencrypted in `keyinfo.json`, so that every device derives the same key and a wrong passphrase is reported as
such. Neither the passphrase nor the key is ever stored with the data: a device that is to sync needs the passphrase,
and storage that is read by someone else shows only ciphertext. Losing the passphrase loses the synced copy (your
devices keep their own).

Object names in the storage are random ids, so they say nothing about the objects either.

## Layout

| Key | Content |
|---|---|
| `keyinfo.json` | the key derivation parameters, unencrypted |
| `objects/<uid>.json` | one Drive object, encrypted |
| `unique/<hash>.json` | which object holds a uniqueness key (one synced setting per name), encrypted |

On S3 the keys sit under a prefix you choose inside the bucket; on WebDAV under the folder you give.

## How devices stay in step

- Every write that changes an object is conditional on the version the device read (S3's ETag; on WebDAV a hash of
  the content, since some servers make ETags from the size and a whole-second time), so two devices that edit at once
  never overwrite each other unseen: the second write is retried on the new state, or, for an edit made from an old
  revision, refused with the stored version, which Drive shows as a conflict, as it does with Warp's server.
- Each device looks for other devices' changes every 30 seconds by listing `objects/`, and loads what changed.
- Some WebDAV servers ignore conditional headers (rclone 1.76.0) and S3-compatible services may ignore them on
  delete (MinIO 2025-10-15): ZapNG checks the version itself just before such a write, which leaves a moment in which
  two devices writing the same object can both succeed, the later one winning.

## Turning it on and off

Drive sync is turned on in Settings, on the cloud sync page, with the storage, its credentials and the sync
passphrase; "Test connection" opens the storage with them first. The credentials and the passphrase are kept in
the system keychain, never in a settings file. ZapNG never waits for the storage while it starts: it opens it in
the background, and when the storage cannot be reached (no network yet) it tells you once and keeps trying, with a
growing pause of up to ten minutes. A wrong passphrase or refused credentials are reported and sync waits until
you change the settings. Objects you made while sync was off are uploaded when you turn it on; turning it off stops
all uploads and polling and leaves every object on your device as it is.

## What is not available

Sharing (guests, link sharing, team drives) needs Warp's server and is not offered. How often an object was run
stays on each device.

## For developers

- `crates/zap_ng_sync/src/store/`: the storage interface (`BlobStore`), its three backends and the encrypting
  wrapper. `cargo test -p zap_ng_sync -- --ignored live_` runs the backends against real servers named by
  `ZAP_NG_TEST_S3_*` and `ZAP_NG_TEST_WEBDAV_*` (see `store/mod_tests.rs`).
- `crates/zap_ng_drive_client/`: `DriveObjectClient`, ZapNG's implementation of Warp's `ObjectClient`
  (`crates/cloud_object_client`), over that interface.
