// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; added the SFTP protocol over the streams of an ssh process, which is the crate's one implementation.

//! SFTP over the streams of an `ssh -s <host> sftp` process: reading and writing remote files
//! and working on directories.

pub mod error;
pub mod subsystem;
pub mod types;

pub use error::SftpError;
pub use subsystem::{SubsystemFile, SubsystemSftp};
pub use types::*;
