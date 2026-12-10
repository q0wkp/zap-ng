// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

mod builder;
mod step;

pub mod test;
pub mod user_defaults;
pub mod util;

pub use builder::Builder;
pub use warp::integration_testing::view_getters;
pub use warpui_core::integration::{AssertionOutcome, TestStep};
