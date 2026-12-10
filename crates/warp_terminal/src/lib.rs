// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

pub mod bootstrap;
pub mod event;
pub mod event_listener;
pub mod focus_env;
#[cfg(not(target_family = "wasm"))]
pub mod local_tty;
pub mod model;
mod runtime;
pub mod shell;
#[cfg(any(test, feature = "test-util"))]
pub mod test_util;
pub mod util;
pub mod writeable_pty;

pub use runtime::*;

pub static ASSETS: warp_assets::Assets = warp_assets::Assets;
