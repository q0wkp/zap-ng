// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! SSH profiles in the application: the model that holds them, and the views that list, edit
//! and connect to them.

mod askpass;
mod model;

pub use askpass::{SshAskpass, SshAskpassEvent};
pub use model::{SshProfiles, SshProfilesEvent};
