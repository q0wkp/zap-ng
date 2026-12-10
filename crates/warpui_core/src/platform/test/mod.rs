// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: MIT AND AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG.

mod app;
mod delegate;

pub use app::App;
pub(crate) use delegate::WindowManager;
pub use delegate::{AppDelegate, FontDB, IntegrationTestDelegate};
