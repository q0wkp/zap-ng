// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Turning the hosts of the earlier SSH manager, a tree of folders and servers in the
//! database, into profiles and groups.

use std::collections::HashSet;

use super::document::{CredentialKind, Profile, ProfileGroup, ProfilesDocument, SharedCredential};
use super::settings::{AuthMethod, LoginScript, ProfileSettings};
use crate::types::{
    AuthType, NodeKind, OneKeyCredentialKind, SshNode, SshOneKeyCredential, SshServerInfo,
};

/// What the earlier SSH manager stored.
#[derive(Clone, Debug, Default)]
pub struct LegacyHosts {
    pub nodes: Vec<SshNode>,
    pub servers: Vec<SshServerInfo>,
    pub credentials: Vec<SshOneKeyCredential>,
}

impl LegacyHosts {
    /// The ids of everything in it.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.nodes.iter().map(|node| node.id.as_str()).chain(
            self.credentials
                .iter()
                .map(|credential| credential.id.as_str()),
        )
    }

    /// Leaves out what `done` names.
    pub fn without(mut self, done: &std::collections::BTreeSet<String>) -> Self {
        self.nodes.retain(|node| !done.contains(&node.id));
        self.servers
            .retain(|server| !done.contains(&server.node_id));
        self.credentials
            .retain(|credential| !done.contains(&credential.id));
        self
    }
}

/// Adds the earlier hosts to `document`: a folder becomes a group and a server a profile, both
/// under the id they had, so that the secrets stored under those ids in the keychain stay
/// theirs. What `document` already holds under an id is left as it is, so running it again
/// changes nothing. `local_user` is the login ssh used for a server stored without a user.
pub fn migrate_legacy_hosts(
    document: &mut ProfilesDocument,
    legacy: &LegacyHosts,
    local_user: &str,
) {
    let folders: HashSet<&str> = legacy
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Folder)
        .map(|node| node.id.as_str())
        .collect();
    let parent_of = |node: &SshNode| {
        node.parent_id
            .as_deref()
            .filter(|parent| folders.contains(parent))
            .unwrap_or_default()
            .to_string()
    };

    for credential in &legacy.credentials {
        if document.credential(&credential.id).is_some() {
            continue;
        }
        document.credentials.push(SharedCredential {
            id: credential.id.clone(),
            label: credential.label.clone(),
            username: credential.username.clone(),
            kind: match credential.kind {
                OneKeyCredentialKind::Password => CredentialKind::Password,
                OneKeyCredentialKind::Key => CredentialKind::Key,
            },
            key_path: credential.key_path.clone().unwrap_or_default(),
        });
    }

    for node in legacy
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Folder)
    {
        if document.group(&node.id).is_some() {
            continue;
        }
        document.groups.push(ProfileGroup {
            id: node.id.clone(),
            name: node.name.clone(),
            parent: parent_of(node),
            ..Default::default()
        });
    }

    for node in legacy
        .nodes
        .iter()
        .filter(|node| node.kind == NodeKind::Server)
    {
        if document.profile(&node.id).is_some() {
            continue;
        }
        let Some(server) = legacy
            .servers
            .iter()
            .find(|server| server.node_id == node.id)
        else {
            continue;
        };
        let user = if server.username.is_empty() {
            local_user
        } else {
            &server.username
        };
        let mut settings = ProfileSettings {
            host: Some(server.host.clone()),
            port: Some(server.port),
            user: Some(user.to_string()),
            ..Default::default()
        };
        match server.auth_type {
            AuthType::Password => settings.auth = Some(AuthMethod::Password),
            AuthType::Key => {
                settings.auth = Some(AuthMethod::PublicKey);
                if let Some(key) = server.key_path.as_ref().filter(|key| !key.is_empty()) {
                    settings.private_keys = Some(vec![key.clone()]);
                }
            }
            AuthType::OneKey => settings.credential = server.credential_id.clone(),
        }
        if let Some(command) = server
            .startup_command
            .as_ref()
            .filter(|command| !command.trim().is_empty())
        {
            // A script that expects nothing is typed as soon as the shell is open.
            settings.scripts = Some(vec![LoginScript {
                send: command.clone(),
                ..Default::default()
            }]);
        }
        settings.zmx_session = server
            .zmx_session
            .clone()
            .filter(|session| !session.is_empty());
        settings.notes = server.notes.clone().filter(|notes| !notes.is_empty());
        let group = parent_of(node);
        settings.strip_inherited(&document.inherited(&group, false, false));
        document.profiles.push(Profile {
            id: node.id.clone(),
            name: node.name.clone(),
            group,
            settings,
            ..Default::default()
        });
    }
}

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod tests;
