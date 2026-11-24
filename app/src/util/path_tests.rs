// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by Tianyu (Sky) Lu in 2026: removed a Windows-only test condition; renamed the Warp and Zap names to ZapNG.

use crate::util::extensions::TrimStringExt;

#[test]
fn test_trim_newline() {
    let mut string = "".to_string();
    string.trim_trailing_newline();
    assert_eq!("", string);

    let mut string = "test\n".to_string();
    string.trim_trailing_newline();
    assert_eq!("test", string);

    let mut string = "   test    \n".to_string();
    string.trim_trailing_newline();
    assert_eq!("   test    ", string);
}

#[test]
fn test_resolve_command() {
    use std::path::Path;

    use crate::util::path::resolve_executable;

    assert_eq!(
        &resolve_executable("/bin/sh").unwrap(),
        Path::new("/bin/sh")
    );
    assert_eq!(
        &resolve_executable("env").unwrap(),
        Path::new("/usr/bin/env")
    );
    // This path exists in the ZapNG repo, so it should resolve. The `../`
    // is because Rust unit tests run from the root of the crate (`app` in
    // this case).
    assert_eq!(
        &resolve_executable("../script/run").unwrap(),
        Path::new("../script/run")
    );
    // `pwd` should always exist (it's also a shell builtin), but we won't
    // assume a specific location.
    assert!(resolve_executable("pwd").is_some());
    assert!(resolve_executable("unlikely-command").is_none());
    assert!(resolve_executable("nonexistent/relative/path").is_none());
    // src/main.rs does exist, but is not executable.
    assert!(resolve_executable("src/main.rs").is_none());
    // Note the trailing space.
    assert!(resolve_executable("zsh ").is_none());
}
