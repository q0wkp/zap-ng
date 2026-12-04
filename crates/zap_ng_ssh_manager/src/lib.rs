// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG; made the SSH profiles the crate's data, with the keychain store of their secrets, the gist sync's records and the reading of the tables of folders and servers.

//! The data of the SSH manager, without any interface: the profiles and what connects to them
//! (`profiles`), the keychain store of their secrets (`secrets`), the gist sync's records in the
//! application's database (`db`, `sync_meta`), and the records of the tables of folders and
//! servers that profiles are made from once (`legacy`).

pub mod db;
pub mod legacy;
pub mod profiles;
pub mod secrets;
pub mod sync_meta;

pub use db::{set_database_path, with_conn};
pub use legacy::{
    AuthType, NodeKind, OneKeyCredentialKind, SshNode, SshOneKeyCredential, SshServerInfo,
};
pub use secrets::{KeychainSecretStore, SecretKind, SshSecretStore, SshSecretStoreError};
pub use sync_meta::{DbVersionStore, SyncMetaError, SyncMetaRepository};
