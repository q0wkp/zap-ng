// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: added a zmx session name to attach to after connecting to a saved server; renamed the Warp and Zap names to ZapNG; kept what the tables of folders and servers hold that a profile is made from.

//! The records of the tables `ssh_nodes`, `ssh_servers` and `ssh_onekey_credentials`, which
//! hold a tree of folders and servers. Nothing writes them: `profiles::migrate` reads them
//! from the application's database, or from one imported from Zap, and makes profiles of them.

/// What a row of `ssh_nodes` is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeKind {
    Folder,
    Server,
}

impl NodeKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "folder" => Some(NodeKind::Folder),
            "server" => Some(NodeKind::Server),
            _ => None,
        }
    }
}

/// How a server authenticates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthType {
    Password,
    Key,
    /// With the shared credential the server names.
    OneKey,
}

impl AuthType {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "password" => Some(AuthType::Password),
            "key" => Some(AuthType::Key),
            "onekey" => Some(AuthType::OneKey),
            _ => None,
        }
    }
}

/// What a shared credential holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OneKeyCredentialKind {
    Password,
    Key,
}

impl OneKeyCredentialKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "password" => Some(OneKeyCredentialKind::Password),
            "key" => Some(OneKeyCredentialKind::Key),
            _ => None,
        }
    }
}

/// A folder or a server of the tree.
#[derive(Clone, Debug)]
pub struct SshNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: NodeKind,
    pub name: String,
    pub sort_order: i32,
}

/// A server's connection settings. Its secrets are in the keychain, under `node_id`.
#[derive(Clone, Debug)]
pub struct SshServerInfo {
    pub node_id: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_type: AuthType,
    pub key_path: Option<String>,
    pub credential_id: Option<String>,
    pub startup_command: Option<String>,
    /// The zmx session attached to once connected.
    pub zmx_session: Option<String>,
    pub notes: Option<String>,
}

impl SshServerInfo {
    pub fn new_default(node_id: String) -> Self {
        Self {
            node_id,
            host: String::new(),
            port: 22,
            username: String::new(),
            auth_type: AuthType::Password,
            key_path: None,
            credential_id: None,
            startup_command: None,
            zmx_session: None,
            notes: None,
        }
    }
}

/// A credential several servers share. Its secret is in the keychain, under `id`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SshOneKeyCredential {
    pub id: String,
    pub label: String,
    pub username: String,
    pub kind: OneKeyCredentialKind,
    pub key_path: Option<String>,
}
