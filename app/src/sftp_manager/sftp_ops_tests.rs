// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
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

/// 测试 shellexpand_path 展开 ~/ 路径
#[test]
fn test_shellexpand_path_home() {
    let home = dirs::home_dir().unwrap_or_default();
    let result = shellexpand_path("~/test");
    if !home.as_os_str().is_empty() {
        assert!(!result.starts_with('~'));
        assert!(result.contains("test"));
    }
}

/// 测试 shellexpand_path 不变绝对路径
#[test]
fn test_shellexpand_path_absolute() {
    let result = shellexpand_path("/absolute/path");
    assert_eq!(result, "/absolute/path");
}

/// 测试 shellexpand_path 不变相对路径
#[test]
fn test_shellexpand_path_relative() {
    let result = shellexpand_path("relative/path");
    assert_eq!(result, "relative/path");
}

/// 测试 shellexpand_path 仅 ~ 不展开
#[test]
fn test_shellexpand_path_tilde_only() {
    let result = shellexpand_path("~");
    assert_eq!(result, "~");
}

/// 测试 shellexpand_path 空路径
#[test]
fn test_shellexpand_path_empty() {
    let result = shellexpand_path("");
    assert_eq!(result, "");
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

/// 测试 shellexpand_path 多级 ~/ 展开
#[test]
fn test_shellexpand_path_home_nested() {
    let result = shellexpand_path("~/a/b/c");
    assert!(!result.starts_with('~'));
    assert!(result.contains("a/b/c"));
}

/// 测试 shellexpand_path 仅 ~ 后跟 / 无附加路径
#[test]
fn test_shellexpand_path_home_root() {
    let result = shellexpand_path("~/");
    let home = dirs::home_dir().unwrap_or_default();
    if !home.as_os_str().is_empty() {
        assert!(!result.starts_with('~'));
    }
}
