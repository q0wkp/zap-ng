// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: declared the module for showing kitty images through Unicode placeholders; renamed the Warp and Zap names to ZapNG.

pub use terminal_model::TerminalModel;

#[cfg(test)]
#[macro_export]
macro_rules! assert_lines_approx_eq {
    ($actual:expr_2021, $expected:expr_2021) => {{
        float_cmp::assert_approx_eq!(
            warpui::units::Lines,
            $actual,
            warpui::units::IntoLines::into_lines($expected)
        )
    }};
}

pub mod alt_screen;
pub mod block;
pub mod blocks;
pub mod bootstrap;
pub mod header_grid;
pub mod rich_content;
pub mod secrets;

pub mod early_output;
pub mod kitty_placeholder;
pub(in crate::terminal) mod lifecycle;
pub mod live_ssh_sessions;
pub mod session;
pub mod terminal_model;
#[cfg(test)]
pub mod test_utils;

pub use lifecycle::{LifecycleRecoveryRecord, StartCommandOutcome};
