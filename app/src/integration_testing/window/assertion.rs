// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

use zap_ng_ui::integration::{AssertionCallback, AssertionOutcome, StepData};
use zap_ng_ui::windowing::WindowManager;
use zap_ng_ui::{async_assert_eq, SingletonEntity};

/// Saves the active window id with the given step data key.
pub fn save_active_window_id<K>(window_key: K) -> AssertionCallback
where
    K: Into<String>,
{
    let window_key = window_key.into();
    Box::new(move |app, _| {
        let window_id = app.read(|ctx| WindowManager::as_ref(ctx).active_window());
        AssertionOutcome::SuccessWithData(StepData::new(
            window_key.clone(),
            window_id.expect("window id present"),
        ))
    })
}

/// Asserts the number of windows that are open.
pub fn assert_num_windows_open(num_windows: usize) -> AssertionCallback {
    Box::new(move |app, _| async_assert_eq!(app.window_ids().len(), num_windows))
}
