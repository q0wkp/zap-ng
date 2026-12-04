// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! What the integration tests of the SSH profile manager are built from: the profiles they
//! start with, and the steps that bring each of its views into a state and take its picture.

mod seed;
mod step;

pub use seed::*;
pub use step::*;
