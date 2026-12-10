// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

mod core;
mod gui;
mod saved_prompts;
mod zero_state;

pub use core::{
    CommonCommandGates, InlineItem, SlashCommandDataSource, SlashCommandDataSourceState,
    UpdatedActiveCommands,
};

pub use gui::{GuiDataSourceArgs, GuiSlashCommandDataSource};
pub(crate) use saved_prompts::*;
pub use zero_state::GuiZeroStateDataSource;
