// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What the integration tests of the SSH profile manager are built from: the profiles they
//! start with, the steps that bring each of its views into a state and take its picture,
//! the steps that follow an `ssh` typed into a terminal to a local sshd, those that run a
//! typed forward as one of the program's, and those that install the SSH extension on a host.

mod configured;
mod disconnect;
mod extension_install;
mod forwards;
mod network;
mod seed;
mod step;
mod typed;

pub use configured::*;
pub use disconnect::*;
pub use extension_install::*;
pub use forwards::*;
pub use seed::*;
pub use step::*;
pub use typed::*;
