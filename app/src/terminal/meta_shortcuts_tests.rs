// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use std::error;

use super::*;

#[test]
fn test_handle_keystroke_despite_composing() -> Result<(), Box<dyn error::Error>> {
    assert!(handle_keystroke_despite_composing(&Keystroke::parse(
        "meta-i"
    )?));
    assert!(handle_keystroke_despite_composing(&Keystroke::parse(
        "meta-u"
    )?));
    assert!(handle_keystroke_despite_composing(&Keystroke::parse(
        "meta-`"
    )?));
    assert!(handle_keystroke_despite_composing(&Keystroke::parse(
        "meta-n"
    )?));
    assert!(handle_keystroke_despite_composing(&Keystroke::parse(
        "meta-e"
    )?));

    assert!(!handle_keystroke_despite_composing(&Keystroke::parse(
        "alt-i"
    )?));
    assert!(!handle_keystroke_despite_composing(&Keystroke::parse(
        "ctrl-i"
    )?));
    assert!(!handle_keystroke_despite_composing(&Keystroke::parse(
        "meta-shift-I"
    )?));

    Ok(())
}
