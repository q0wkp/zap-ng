// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; removed Warp's Stable, Preview, Dev and Local channels.

mod config;
mod state;

use std::fmt;

pub use config::*;
pub use state::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// The ZapNG app, in release and debug builds alike.
    Oss,

    /// The integration test build.
    Integration,
}

impl Channel {
    /// Returns the CLI command name corresponding to this channel.
    pub fn cli_command_name(&self) -> &'static str {
        match self {
            Channel::Integration => "oz-integration",
            Channel::Oss => "zap-ng",
        }
    }

    /// Returns the ZapNG Control CLI command name corresponding to this channel.
    pub fn warpctrl_command_name(&self) -> &'static str {
        match self {
            Channel::Integration => "zapngctrl-integration",
            Channel::Oss => "zapngctrl-oss",
        }
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Channel::Integration => "integration",
            Channel::Oss => "zap-ng",
        })
    }
}
