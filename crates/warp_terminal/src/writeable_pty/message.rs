// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: removed the Windows-only ChildExited message; added the Release message.

use std::borrow::Cow;

use crate::SizeInfo;

/// Messages that may be sent to the `EventLoop`.
#[derive(Debug)]
pub enum Message {
    /// Data that should be written to the PTY.
    Input(Cow<'static, [u8]>),

    /// Indicates that the `EventLoop` should be shut down.
    Shutdown,

    /// Stops the `EventLoop` and closes its copy of the PTY without ending the shell, which
    /// another program (zmx) now serves through a copy of the PTY of its own.
    Release,

    /// Instruction to resize the PTY.
    Resize(SizeInfo),
}
