// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Reading whether each permission is granted, and the system's own ways of asking for one.
//! Only macOS has these permissions; elsewhere nothing is probed or asked.

use super::permission::{Permission, Statuses};

/// The statuses the probes can read, for the app `bundle_id`. The local network is probed
/// only when `local_network` is set, since the first probe makes macOS ask the user.
/// Notifications are left unknown: the dialog asks warpui for them.
pub(super) fn probe(local_network: bool, bundle_id: &str) -> Statuses {
    let mut statuses = Statuses::default();
    statuses.set(Permission::FullDiskAccess, imp::full_disk_access());
    if local_network {
        statuses.set(Permission::LocalNetwork, imp::local_network());
    }
    statuses.set(Permission::DeveloperTools, imp::developer_tools(bundle_id));
    statuses.set(Permission::Accessibility, imp::accessibility());
    statuses
}

pub(super) use imp::{ask_for_accessibility, reveal_app, show_developer_tools_pane};

#[cfg(target_os = "macos")]
mod imp {
    use std::fs::File;
    use std::net::{Ipv4Addr, UdpSocket};
    use std::process::Stdio;

    use command::blocking::Command;
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::string::{CFString, CFStringRef};

    use super::super::permission::{
        MDNS_GROUP, MDNS_PORT, MDNS_SERVICES_QUERY, PermissionStatus, SYSTEM_TCC_DATABASE,
        SYSTEM_TCC_DATABASE_URI, app_bundle, developer_tools_from, developer_tools_query,
        full_disk_access_from, local_network_from,
    };

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
        static kAXTrustedCheckOptionPrompt: CFStringRef;
    }

    pub fn full_disk_access() -> PermissionStatus {
        full_disk_access_from(File::open(SYSTEM_TCC_DATABASE).map(drop))
    }

    pub fn local_network() -> PermissionStatus {
        match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
            Ok(socket) => local_network_from(
                socket.send_to(MDNS_SERVICES_QUERY, (Ipv4Addr::from(MDNS_GROUP), MDNS_PORT)),
            ),
            Err(_) => PermissionStatus::Unknown,
        }
    }

    /// Read from the system's TCC database, which needs Full Disk Access: unknown without it.
    pub fn developer_tools(bundle_id: &str) -> PermissionStatus {
        let Some(query) = developer_tools_query(bundle_id) else {
            return PermissionStatus::Unknown;
        };
        match Command::new("/usr/bin/sqlite3")
            .arg("-readonly")
            .arg(SYSTEM_TCC_DATABASE_URI)
            .arg(query)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            Ok(output) => developer_tools_from(
                output.status.success(),
                &String::from_utf8_lossy(&output.stdout),
            ),
            Err(_) => PermissionStatus::Unknown,
        }
    }

    pub fn accessibility() -> PermissionStatus {
        // SAFETY: a plain query of the calling process's own trust.
        if unsafe { AXIsProcessTrusted() } != 0 {
            PermissionStatus::Granted
        } else {
            PermissionStatus::NotGranted
        }
    }

    /// Asks the system for Accessibility: it shows its own dialog, which adds ZapNG to the
    /// list of Accessibility and offers to open it.
    pub fn ask_for_accessibility() {
        // SAFETY: `kAXTrustedCheckOptionPrompt` is a constant CFString of the framework, valid
        // for the life of the process.
        let key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
        let options = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::true_value())]);
        // SAFETY: `options` is a valid dictionary for the duration of the call.
        unsafe {
            AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef());
        }
    }

    /// Selects ZapNG's app bundle in a Finder window, from where it is dragged into a list of
    /// System Settings that lacks it. Does nothing for a build that runs outside a bundle.
    pub fn reveal_app() {
        let Some(bundle) = std::env::current_exe()
            .ok()
            .and_then(|exe| app_bundle(&exe))
        else {
            return;
        };
        if let Err(error) = Command::new("/usr/bin/open")
            .arg("-R")
            .arg(&bundle)
            .stdin(Stdio::null())
            .spawn()
        {
            log::warn!("Could not show {} in Finder: {error}", bundle.display());
        }
    }

    /// Makes the Developer Tools list appear in System Settings, which macOS shows only once
    /// it has been asked for. Blocks until spctl has done it.
    pub fn show_developer_tools_pane() {
        match Command::new("/usr/sbin/spctl")
            .args(["developer-mode", "enable-terminal"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            Ok(status) if !status.success() => {
                log::warn!("spctl developer-mode enable-terminal failed: {status}");
            }
            Ok(_) => {}
            Err(error) => log::warn!("Could not run spctl: {error}"),
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::super::permission::PermissionStatus;

    pub fn full_disk_access() -> PermissionStatus {
        PermissionStatus::Unknown
    }

    pub fn local_network() -> PermissionStatus {
        PermissionStatus::Unknown
    }

    pub fn developer_tools(_bundle_id: &str) -> PermissionStatus {
        PermissionStatus::Unknown
    }

    pub fn accessibility() -> PermissionStatus {
        PermissionStatus::Unknown
    }

    pub fn ask_for_accessibility() {}

    pub fn reveal_app() {}

    pub fn show_developer_tools_pane() {}
}
