// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn the_preamble_is_one_line_that_stays_out_of_history() {
    let line = preamble(&WrapperSettings {
        hosts_denylist: vec!["^prod-.*$".to_owned(), "it's\\d".to_owned()],
        reuse_control_master: true,
        keepalive: false,
        timeouts: vec![
            ("ZAP_NG_SSH_KEEPALIVE_INTERVAL", "30".to_owned()),
            ("ZAP_NG_SSH_CONNECT_TIMEOUT", "$(reboot)".to_owned()),
        ],
    });

    assert_eq!(
        line,
        concat!(
            " ZAP_NG_NESTED_SSH=1 WARP_USE_SSH_WRAPPER=1 SSH_SOCKET_DIR=\"$HOME/.ssh\"",
            " WARP_SSH_REUSE_CONTROL_MASTER=1 WARP_SSH_KEEPALIVE=0",
            " ZAP_NG_SSH_KEEPALIVE_INTERVAL=30",
            " WARP_SSH_HOSTS_DENYLIST=$'^prod-.*$\\nit\\'s\\\\d'\n"
        )
    );
    assert_eq!(line.matches('\n').count(), 1);
}

/// bash reads the line as the settings say, whatever the denylist holds.
#[test]
fn bash_reads_the_denylist_back_unchanged() {
    let denylist = vec![
        "a'b".to_owned(),
        "c\\d \"e\" $(touch /tmp/zap-ng-never) `x`".to_owned(),
    ];
    let line = preamble(&WrapperSettings {
        hosts_denylist: denylist.clone(),
        ..Default::default()
    });

    let output = command::blocking::Command::new("bash")
        .arg("-c")
        .arg(format!(
            "{line}printf '%s|%s|%s' \"$ZAP_NG_NESTED_SSH\" \"$WARP_USE_SSH_WRAPPER\" \"$WARP_SSH_HOSTS_DENYLIST\""
        ))
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();

    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("1|1|{}", denylist.join("\n"))
    );
}
