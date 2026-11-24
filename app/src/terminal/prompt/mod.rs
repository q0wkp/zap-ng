// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use zap_ng_util::path::user_friendly_path;

use super::model::session::SessionType;
use crate::terminal::model::block::Block;
use crate::terminal::model::session::Sessions;

pub fn home_dir_for_block(block: &Block, sessions: &Sessions) -> Option<String> {
    match block.session_id() {
        Some(session_id) => {
            let session = sessions.get(session_id);
            session.and_then(|session| session.home_dir().map(|directory| directory.to_owned()))
        }
        None => None,
    }
}

pub fn user_and_host_name_string(
    session_type: SessionType,
    hostname: &str,
    user: &str,
) -> Option<String> {
    match session_type {
        SessionType::Local => None,
        SessionType::ZapNGifiedRemote { .. } => Some(format!("{user}@{hostname}:")),
    }
}

pub fn display_path_string(path: Option<&String>, home_dir: Option<&str>) -> String {
    if let Some(path) = path {
        user_friendly_path(path, home_dir).to_string()
    } else {
        ">".to_string()
    }
}
