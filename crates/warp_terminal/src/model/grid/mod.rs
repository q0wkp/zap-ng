// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: renamed the Warp and Zap names to ZapNG.

pub mod cell;
mod cell_type;
mod dimensions;
pub mod flat_storage;
pub mod hyperlink_registry;
pub mod row;

pub use cell_type::CellType;
pub use dimensions::Dimensions;
pub use flat_storage::FlatStorage;
pub use hyperlink_registry::{HyperlinkId, HyperlinkRegistry, MAX_DISTINCT_ENTRIES};
