// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

/// 测试 SftpOpsError::Connection Display 输出
#[test]
fn test_sftp_ops_error_display_connection() {
    assert_eq!(
        SftpOpsError::Connection("refused".into()).to_string(),
        "Connection error: refused"
    );
}

/// 测试 SftpOpsError::Operation Display 输出
#[test]
fn test_sftp_ops_error_display_operation() {
    assert_eq!(
        SftpOpsError::Operation("not found".into()).to_string(),
        "Operation error: not found"
    );
}

/// 测试 SftpOpsError::LocalIo Display 输出
#[test]
fn test_sftp_ops_error_display_local_io() {
    assert_eq!(
        SftpOpsError::LocalIo("disk full".into()).to_string(),
        "Local IO error: disk full"
    );
}

/// 测试 SftpOpsError::NoCredentials Display 输出
#[test]
fn test_sftp_ops_error_display_no_credentials() {
    assert_eq!(
        SftpOpsError::NoCredentials("no key".into()).to_string(),
        "Credentials not found: no key"
    );
}

/// 测试 SftpOpsError::Cancelled Display 输出
#[test]
fn test_sftp_ops_error_display_cancelled() {
    assert_eq!(SftpOpsError::Cancelled.to_string(), "Transfer cancelled");
}

/// 测试从 std::io::Error 转换为 SftpOpsError
#[test]
fn test_sftp_ops_error_from_io_error() {
    let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
    let ops_err: SftpOpsError = io_err.into();
    assert!(matches!(ops_err, SftpOpsError::LocalIo(_)));
}

/// 测试从 zap_ng_sftp::SftpError 转换为 SftpOpsError
#[test]
fn test_sftp_ops_error_from_sftp_error() {
    let sftp_err = zap_ng_sftp::SftpError::General("test error".into());
    let ops_err: SftpOpsError = sftp_err.into();
    assert!(matches!(ops_err, SftpOpsError::Operation(_)));
}

/// The reason shown beside a failed operation is what the server, the system or ssh said,
/// on one line and without the kind of error in front.
#[test]
fn the_reason_of_an_error_is_one_line_of_what_was_said() {
    let refused: SftpOpsError =
        zap_ng_sftp::SftpError::PermissionDenied("/srv/a.txt".into()).into();
    assert_eq!(refused.reason(), "Permission denied: /srv/a.txt");
    let full: SftpOpsError = zap_ng_sftp::SftpError::Status {
        message: "Failure".into(),
        path: "/srv/a.txt.sftp_partial".into(),
    }
    .into();
    assert_eq!(full.reason(), "Failure: /srv/a.txt.sftp_partial");
    assert_eq!(
        SftpOpsError::LocalIo("No space left on device (os error 28)".into()).reason(),
        "No space left on device (os error 28)"
    );
    // Of ssh's lines the last names why it gave up.
    let ssh = SftpOpsError::Connection(
        "Warning: Permanently added 'example.com' (ED25519) to the list of known hosts.\n\
         root@example.com: Permission denied (publickey,password)."
            .into(),
    );
    assert_eq!(
        ssh.reason(),
        "root@example.com: Permission denied (publickey,password)."
    );
}

#[test]
fn what_ssh_said_last_is_the_reason_it_gave_up() {
    let refused = "Warning: Permanently added 'example.com' (ED25519) to the list of known hosts.\r\n\
        root@example.com: Permission denied (publickey,password).\r\n";
    assert_eq!(
        ssh_failure_message(refused, "closed"),
        "Warning: Permanently added 'example.com' (ED25519) to the list of known hosts.\n\
         root@example.com: Permission denied (publickey,password)."
    );

    // Of a long notice only the end is kept, without the frame around it.
    let changed = "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\n\
        @    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n\
        @@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\n\
        IT IS POSSIBLE THAT SOMEONE IS DOING SOMETHING NASTY!\n\
        Offending ED25519 key in /home/me/.ssh/known_hosts:4\n\
        Host key for example.com has changed and you have requested strict checking.\n\
        Host key verification failed.\n";
    assert_eq!(
        ssh_failure_message(changed, "closed"),
        "Offending ED25519 key in /home/me/.ssh/known_hosts:4\n\
         Host key for example.com has changed and you have requested strict checking.\n\
         Host key verification failed."
    );
}

#[test]
fn an_ssh_that_said_nothing_leaves_the_protocols_error() {
    assert_eq!(
        ssh_failure_message("", "the connection was closed"),
        "the connection was closed"
    );
    assert_eq!(ssh_failure_message(" \n@@@@\n", "closed"), "closed");
}

/// Whether `ssh` is among the programs on `PATH`.
fn ssh_is_installed() -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| directory.join("ssh").is_file())
    })
}

#[test]
fn an_ssh_that_cannot_connect_reports_what_ssh_said() {
    if !ssh_is_installed() {
        eprintln!("no ssh on this machine: not checked");
        return;
    }
    // Nothing listens on port 1 of this machine; ssh's own configuration is left out and
    // nothing may be asked.
    let launch = SftpLaunch {
        args: [
            "-F",
            "/dev/null",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=5",
            "-p",
            "1",
            "-s",
            "--",
            "127.0.0.1",
            "sftp",
        ]
        .map(str::to_string)
        .to_vec(),
        env: Vec::new(),
    };
    let process = SshProcess::spawn(&launch).expect("ssh starts");
    match process.open_sftp() {
        Err(SftpOpsError::Connection(message)) => {
            assert!(message.contains("127.0.0.1"), "{message}");
        }
        Err(other) => panic!("unexpected error: {other}"),
        Ok(_) => panic!("connected to a port nothing listens on"),
    }
    // The streams are used up: a second attempt says so and does not wait.
    assert!(matches!(
        process.open_sftp(),
        Err(SftpOpsError::Connection(_))
    ));
}

// ==================== bool_to_rwx 测试 ====================

/// 测试全部权限 rwx
#[test]
fn test_bool_to_rwx_all_true() {
    assert_eq!(bool_to_rwx(true, true, true), "rwx");
}

/// 测试全部无权限
#[test]
fn test_bool_to_rwx_all_false() {
    assert_eq!(bool_to_rwx(false, false, false), "---");
}

/// 测试仅读权限
#[test]
fn test_bool_to_rwx_read_only() {
    assert_eq!(bool_to_rwx(true, false, false), "r--");
}

/// 测试仅写权限
#[test]
fn test_bool_to_rwx_write_only() {
    assert_eq!(bool_to_rwx(false, true, false), "-w-");
}

/// 测试仅执行权限
#[test]
fn test_bool_to_rwx_exec_only() {
    assert_eq!(bool_to_rwx(false, false, true), "--x");
}

/// 测试读写权限
#[test]
fn test_bool_to_rwx_read_write() {
    assert_eq!(bool_to_rwx(true, true, false), "rw-");
}

/// 测试读执行权限
#[test]
fn test_bool_to_rwx_read_exec() {
    assert_eq!(bool_to_rwx(true, false, true), "r-x");
}

/// 测试写执行权限
#[test]
fn test_bool_to_rwx_write_exec() {
    assert_eq!(bool_to_rwx(false, true, true), "-wx");
}

/// 测试返回值长度始终为 3
#[test]
fn test_bool_to_rwx_length() {
    for r in [true, false] {
        for w in [true, false] {
            for x in [true, false] {
                assert_eq!(bool_to_rwx(r, w, x).len(), 3);
            }
        }
    }
}

/// 测试每个位置字符只可能是目标字符
#[test]
fn test_bool_to_rwx_valid_chars() {
    for r in [true, false] {
        for w in [true, false] {
            for x in [true, false] {
                let s = bool_to_rwx(r, w, x);
                let chars: Vec<char> = s.chars().collect();
                assert!((chars[0] == 'r') || (chars[0] == '-'));
                assert!((chars[1] == 'w') || (chars[1] == '-'));
                assert!((chars[2] == 'x') || (chars[2] == '-'));
            }
        }
    }
}

// ==================== SftpOpsError 边界场景测试 ====================

/// 测试 SftpOpsError::Connection 空消息
#[test]
fn test_sftp_ops_error_connection_empty() {
    assert_eq!(
        SftpOpsError::Connection(String::new()).to_string(),
        "Connection error: "
    );
}

/// 测试 SftpOpsError::Operation 空消息
#[test]
fn test_sftp_ops_error_operation_empty() {
    assert_eq!(
        SftpOpsError::Operation(String::new()).to_string(),
        "Operation error: "
    );
}

/// 测试 SftpOpsError::LocalIo 空消息
#[test]
fn test_sftp_ops_error_local_io_empty() {
    assert_eq!(
        SftpOpsError::LocalIo(String::new()).to_string(),
        "Local IO error: "
    );
}

/// 测试 SftpOpsError::NoCredentials 空消息
#[test]
fn test_sftp_ops_error_no_credentials_empty() {
    assert_eq!(
        SftpOpsError::NoCredentials(String::new()).to_string(),
        "Credentials not found: "
    );
}

/// 测试 SftpOpsError::Cancelled 始终为固定文本
#[test]
fn test_sftp_ops_error_cancelled_consistent() {
    let s1 = SftpOpsError::Cancelled.to_string();
    let s2 = SftpOpsError::Cancelled.to_string();
    assert_eq!(s1, s2);
    assert_eq!(s1, "Transfer cancelled");
}
