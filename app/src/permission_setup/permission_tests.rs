// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::io;
use std::path::{Path, PathBuf};

use super::*;

#[test]
fn permissions_are_listed_in_the_order_of_their_index() {
    for (position, permission) in Permission::ALL.into_iter().enumerate() {
        assert_eq!(permission.index(), position);
    }
    assert_eq!(
        Permission::ALL
            .iter()
            .filter(|permission| permission.is_optional())
            .collect::<Vec<_>>(),
        vec![&Permission::Accessibility]
    );
}

#[test]
fn statuses_start_unknown_and_keep_what_is_set() {
    let mut statuses = Statuses::default();
    assert_eq!(
        statuses.get(Permission::LocalNetwork),
        PermissionStatus::Unknown
    );
    statuses.set(Permission::LocalNetwork, PermissionStatus::Granted);
    assert!(statuses.get(Permission::LocalNetwork).is_granted());
    assert_eq!(
        statuses.get(Permission::FullDiskAccess),
        PermissionStatus::Unknown
    );
}

#[test]
fn full_disk_access_is_read_from_opening_the_tcc_database() {
    assert_eq!(full_disk_access_from(Ok(())), PermissionStatus::Granted);
    assert_eq!(
        full_disk_access_from(Err(io::Error::from_raw_os_error(1))),
        PermissionStatus::NotGranted,
        "EPERM is what the system answers without Full Disk Access"
    );
    assert_eq!(
        full_disk_access_from(Err(io::ErrorKind::NotFound.into())),
        PermissionStatus::Unknown
    );
}

#[test]
fn the_local_network_is_refused_with_no_route_to_host() {
    assert_eq!(local_network_from(Ok(46)), PermissionStatus::Granted);
    assert_eq!(
        local_network_from(Err(io::ErrorKind::HostUnreachable.into())),
        PermissionStatus::NotGranted
    );
    assert_eq!(
        local_network_from(Err(io::ErrorKind::NetworkUnreachable.into())),
        PermissionStatus::Unknown,
        "no network at all tells nothing of the permission"
    );
}

#[test]
fn the_developer_tools_query_takes_only_a_plain_bundle_identifier() {
    let query = developer_tools_query("dev.q0wkp.zapng").expect("a plain identifier");
    assert!(query.contains("client = 'dev.q0wkp.zapng'"));
    assert!(query.contains("service = 'kTCCServiceDeveloperTool'"));
    assert_eq!(developer_tools_query(""), None);
    assert_eq!(developer_tools_query("dev.q0wkp.zapng' OR '1'='1"), None);
}

#[test]
fn developer_tools_are_granted_only_for_an_auth_value_of_two() {
    assert_eq!(developer_tools_from(true, "2\n"), PermissionStatus::Granted);
    assert_eq!(
        developer_tools_from(true, "0\n"),
        PermissionStatus::NotGranted
    );
    assert_eq!(developer_tools_from(true, ""), PermissionStatus::NotGranted);
    assert_eq!(developer_tools_from(false, ""), PermissionStatus::Unknown);
}

#[test]
fn the_app_bundle_is_found_above_the_executable() {
    assert_eq!(
        app_bundle(Path::new("/Applications/ZapNG.app/Contents/MacOS/zap-ng")),
        Some(PathBuf::from("/Applications/ZapNG.app"))
    );
    assert_eq!(app_bundle(Path::new("/tmp/target/debug/zap-ng")), None);
}

#[test]
fn the_notifications_pane_names_the_app() {
    assert_eq!(
        Permission::Notifications.settings_url("dev.q0wkp.zapng"),
        "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=dev.q0wkp.zapng"
    );
    assert!(
        Permission::FullDiskAccess
            .settings_url("dev.q0wkp.zapng")
            .ends_with("?Privacy_AllFiles")
    );
}

#[test]
fn the_mdns_query_is_one_well_formed_question() {
    let query = MDNS_SERVICES_QUERY;
    // The header: one question and nothing else.
    assert_eq!(&query[4..6], &[0, 1]);
    assert_eq!(&query[6..12], &[0; 6]);
    // The name, label by label.
    let mut labels = Vec::new();
    let mut at = 12;
    while query[at] != 0 {
        let length = query[at] as usize;
        labels.push(std::str::from_utf8(&query[at + 1..at + 1 + length]).unwrap());
        at += 1 + length;
    }
    assert_eq!(labels, ["_services", "_dns-sd", "_udp", "local"]);
    // Type PTR, class IN, and nothing after them.
    assert_eq!(&query[at + 1..], &[0, 12, 0, 1]);
}
