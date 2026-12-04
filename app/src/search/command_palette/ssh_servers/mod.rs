// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG; listed the SSH profiles.

//! The command palette's source of SSH profiles: the profiles the selector lists, matched by
//! name and by host, each opening a tab connected to it.

pub mod data_source;
pub mod search_item;

pub use data_source::SshProfilesDataSource;
pub use search_item::SshProfileSearchItem;
