// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn no_team_allows_ai_in_remote_sessions() {
    let workspaces = UserWorkspaces::new(vec![], None);

    assert!(workspaces.is_ai_allowed_in_remote_sessions());
}
