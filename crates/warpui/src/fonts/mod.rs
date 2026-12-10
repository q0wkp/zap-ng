// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: MIT AND AGPL-3.0-only
// Modified by q0wkp in 2026: added the tests of the family aliases; renamed the Warp and Zap names to ZapNG.

#[cfg(native)]
#[cfg_attr(not(macos), allow(dead_code))]
pub mod font_kit;

#[cfg(test)]
#[path = "text_layout_tests.rs"]
mod text_layout_tests;

#[cfg(test)]
#[path = "zap_ng_family_aliases_tests.rs"]
mod zap_ng_family_aliases_tests;

#[cfg(all(test, target_os = "macos"))]
pub(crate) use text_layout_tests::collect_line_caret_position_starts;
#[cfg(test)]
pub(crate) use text_layout_tests::{collect_glyph_indices, init_fonts};
pub use warpui_core::fonts::*;
