// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; dropped the errors of the libssh2 session; gave a server's status an error of its own, which leads with the server's message.

//! What an SFTP operation fails with.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum SftpError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Connection failed: {0}")]
    ConnectionFailed(String),

    #[error("File not found: {0}")]
    NoSuchFile(String),

    #[error("Permission denied: {0}")]
    PermissionDenied(String),

    /// A status the server answered with: its own message first, then the file asked about,
    /// so that a reader who sees only the start of the line still sees the reason.
    #[error("{message}: {path}")]
    Status { message: String, path: String },

    #[error("Operation failed: {0}")]
    General(String),
}
