// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The permissions the setup asks for, and what the raw result of each probe means.

// The probes that read these results run on macOS alone.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::io;
use std::path::{Path, PathBuf};

use warp_core::ui::icons::Icon;

/// A macOS permission the setup asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    /// Lets programs in the terminal read and write every file, the folders macOS protects
    /// (Desktop, Documents, Downloads, other apps' data) included, without asking each time.
    FullDiskAccess,
    /// Lets programs in the terminal reach hosts on the local network: since macOS 15 only the
    /// system's own Terminal is exempt, and in any other terminal ssh to a host there fails
    /// with "No route to host" until it is granted.
    LocalNetwork,
    /// Lets programs built in the terminal start without the system's security scan.
    DeveloperTools,
    /// Lets ZapNG notify when a command finishes or an agent needs the user.
    Notifications,
    /// Lets programs in the terminal press keys and control windows. Optional: ZapNG itself
    /// does not need it.
    Accessibility,
}

impl Permission {
    /// Every permission, in the order the dialog lists them: the optional one last.
    pub const ALL: [Permission; 5] = [
        Permission::FullDiskAccess,
        Permission::LocalNetwork,
        Permission::DeveloperTools,
        Permission::Notifications,
        Permission::Accessibility,
    ];

    /// The permission's place in [`Self::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn is_optional(self) -> bool {
        matches!(self, Permission::Accessibility)
    }

    pub fn icon(self) -> Icon {
        match self {
            Permission::FullDiskAccess => Icon::Folder,
            Permission::LocalNetwork => Icon::Globe,
            Permission::DeveloperTools => Icon::Tool,
            Permission::Notifications => Icon::Bell,
            Permission::Accessibility => Icon::Hand,
        }
    }

    pub fn title(self) -> String {
        match self {
            Permission::FullDiskAccess => crate::t!("permission-setup-full-disk-access"),
            Permission::LocalNetwork => crate::t!("permission-setup-local-network"),
            Permission::DeveloperTools => crate::t!("permission-setup-developer-tools"),
            Permission::Notifications => crate::t!("permission-setup-notifications"),
            Permission::Accessibility => crate::t!("permission-setup-accessibility"),
        }
    }

    pub fn description(self) -> String {
        match self {
            Permission::FullDiskAccess => {
                crate::t!("permission-setup-full-disk-access-description")
            }
            Permission::LocalNetwork => crate::t!("permission-setup-local-network-description"),
            Permission::DeveloperTools => {
                crate::t!("permission-setup-developer-tools-description")
            }
            Permission::Notifications => crate::t!("permission-setup-notifications-description"),
            Permission::Accessibility => crate::t!("permission-setup-accessibility-description"),
        }
    }

    /// The pane of System Settings where the permission is turned on.
    pub fn settings_url(self, bundle_id: &str) -> String {
        const PRIVACY: &str = "x-apple.systempreferences:com.apple.preference.security";
        match self {
            Permission::FullDiskAccess => format!("{PRIVACY}?Privacy_AllFiles"),
            Permission::LocalNetwork => format!("{PRIVACY}?Privacy_LocalNetwork"),
            Permission::DeveloperTools => format!("{PRIVACY}?Privacy_DevTools"),
            Permission::Accessibility => format!("{PRIVACY}?Privacy_Accessibility"),
            Permission::Notifications => format!(
                "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={bundle_id}"
            ),
        }
    }

    /// Whether it is turned on by finding ZapNG in a list of System Settings that ZapNG may
    /// be missing from until it is dragged in: the system adds an app to these lists only
    /// when the user does.
    pub fn may_need_adding_to_list(self) -> bool {
        matches!(
            self,
            Permission::FullDiskAccess | Permission::DeveloperTools
        )
    }
}

/// Whether a permission is granted, as far as ZapNG can tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PermissionStatus {
    Granted,
    NotGranted,
    /// Not known: not probed yet, or the probe could not tell.
    #[default]
    Unknown,
}

impl PermissionStatus {
    pub fn is_granted(self) -> bool {
        self == PermissionStatus::Granted
    }
}

/// The status of every permission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Statuses([PermissionStatus; 5]);

impl Statuses {
    pub fn get(&self, permission: Permission) -> PermissionStatus {
        self.0[permission.index()]
    }

    pub fn set(&mut self, permission: Permission, status: PermissionStatus) {
        self.0[permission.index()] = status;
    }
}

/// The system's TCC database, which only a process with Full Disk Access can open.
pub(super) const SYSTEM_TCC_DATABASE: &str = "/Library/Application Support/com.apple.TCC/TCC.db";

/// The same database as an SQLite URI, opened without writing anything beside it: its
/// directory belongs to root.
pub(super) const SYSTEM_TCC_DATABASE_URI: &str =
    "file:/Library/Application%20Support/com.apple.TCC/TCC.db?mode=ro&immutable=1";

/// Opening the system's TCC database: granted when it opens, not granted when the system
/// refuses it.
pub(super) fn full_disk_access_from(opened: io::Result<()>) -> PermissionStatus {
    match opened {
        Ok(()) => PermissionStatus::Granted,
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            PermissionStatus::NotGranted
        }
        Err(_) => PermissionStatus::Unknown,
    }
}

/// Sending a datagram to the local network: macOS refuses it with "No route to host" while
/// the permission is not granted.
pub(super) fn local_network_from(sent: io::Result<usize>) -> PermissionStatus {
    match sent {
        Ok(_) => PermissionStatus::Granted,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::HostUnreachable | io::ErrorKind::PermissionDenied
            ) =>
        {
            PermissionStatus::NotGranted
        }
        Err(_) => PermissionStatus::Unknown,
    }
}

/// The query of Developer Tools in the TCC database for the app `bundle_id`, or none for an
/// identifier that cannot go into it as it is.
pub(super) fn developer_tools_query(bundle_id: &str) -> Option<String> {
    let plain = !bundle_id.is_empty()
        && bundle_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    plain.then(|| {
        format!(
            "SELECT auth_value FROM access WHERE service = 'kTCCServiceDeveloperTool' \
             AND client = '{bundle_id}' AND client_type = 0;"
        )
    })
}

/// The answer of sqlite3 to [`developer_tools_query`]: an `auth_value` of 2 is allowed, any
/// other value or no row is not. A failed run (the database could not be opened without Full
/// Disk Access) tells nothing.
pub(super) fn developer_tools_from(succeeded: bool, stdout: &str) -> PermissionStatus {
    if !succeeded {
        return PermissionStatus::Unknown;
    }
    if stdout.lines().any(|line| line.trim() == "2") {
        PermissionStatus::Granted
    } else {
        PermissionStatus::NotGranted
    }
}

/// The app bundle the executable `exe` runs from, which is what the user drags into a list
/// of System Settings; none for a build that runs outside a bundle.
pub(super) fn app_bundle(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))
        .map(Path::to_path_buf)
}

/// mDNS's group and port, where the local network probe sends its query.
pub(super) const MDNS_GROUP: [u8; 4] = [224, 0, 0, 251];
pub(super) const MDNS_PORT: u16 = 5353;

/// A standard mDNS query for the list of service types (`_services._dns-sd._udp.local`, PTR),
/// the most ordinary datagram a host sends to the local network.
pub(super) const MDNS_SERVICES_QUERY: &[u8] = &[
    0x00, 0x00, // id
    0x00, 0x00, // flags: a standard query
    0x00, 0x01, // one question
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // no answers, authorities or additional records
    9, b'_', b's', b'e', b'r', b'v', b'i', b'c', b'e', b's', //
    7, b'_', b'd', b'n', b's', b'-', b's', b'd', //
    4, b'_', b'u', b'd', b'p', //
    5, b'l', b'o', b'c', b'a', b'l', //
    0x00, // end of the name
    0x00, 0x0c, // type PTR
    0x00, 0x01, // class IN
];

#[cfg(test)]
#[path = "permission_tests.rs"]
mod tests;
