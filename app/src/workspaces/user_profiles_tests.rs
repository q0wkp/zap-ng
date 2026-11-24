// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn displayable_identifier_prefers_local_display_name() {
    let uid = UserUid::new("local-user-1");
    let profiles = UserProfiles::new(vec![UserProfileWithUID {
        local_user_uid: uid,
        display_name: Some("Local User".to_string()),
        email: "local@example.com".to_string(),
        photo_url: String::new(),
    }]);

    assert_eq!(
        profiles.displayable_identifier_for_uid(uid),
        Some("Local User".to_string())
    );
}

#[test]
fn displayable_identifier_falls_back_to_email_for_local_cache() {
    let uid = UserUid::new("local-user-2");
    let profiles = UserProfiles::new(vec![UserProfileWithUID {
        local_user_uid: uid,
        display_name: Some(String::new()),
        email: "fallback@example.com".to_string(),
        photo_url: String::new(),
    }]);

    assert_eq!(
        profiles.displayable_identifier_for_email("fallback@example.com"),
        Some("fallback@example.com".to_string())
    );
}
