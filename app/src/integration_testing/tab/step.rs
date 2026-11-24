// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use zap_ng_ui::integration::TestStep;

use crate::integration_testing::step::new_step_with_default_assertions;
use crate::integration_testing::tab::assert_tab_title;

/// Checks whether the current tab has an expected title.
/// #Panics if any of the assertions fail (including if the tab title doesn't match
/// `expected_tab_title`)
pub fn tab_title_step(assertion_name: &str, expected_tab_title: String) -> TestStep {
    new_step_with_default_assertions(assertion_name)
        .add_assertion(assert_tab_title(0, expected_tab_title))
}
