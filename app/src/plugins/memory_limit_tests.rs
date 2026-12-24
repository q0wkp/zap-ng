// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn an_amount_is_read_in_megabytes_or_gigabytes() {
    for (text, shown, bytes) in [
        ("512 MB", "512 MB", 512 << 20),
        (" 512mb ", "512 MB", 512 << 20),
        ("512", "512 MB", 512 << 20),
        ("1024 MB", "1 GB", 1 << 30),
        ("1.5 GB", "1.5 GB", 3 << 29),
        ("0.5GB", "512 MB", 512 << 20),
        ("4 GB", "4 GB", 4 << 30),
    ] {
        let limit: MemoryLimit = text.parse().unwrap();
        assert_eq!(limit.to_string(), shown, "{text}");
        assert_eq!(limit.bytes(), bytes, "{text}");
        assert_eq!(shown.parse(), Ok(limit));
    }
}

#[test]
fn what_is_no_amount_or_more_than_the_sandbox_gives_is_refused() {
    for text in [
        "", "MB", "0", "0 MB", "0.1 MB", "-5 MB", "many", "5 TB", "1e3 MB", "inf", "1.2.3", "5 5",
    ] {
        assert_eq!(
            text.parse::<MemoryLimit>(),
            Err(BadMemoryLimit::NoAmount),
            "{text}"
        );
    }
    for text in ["4097 MB", "4.1 GB", "99999999999999999999 GB"] {
        assert_eq!(
            text.parse::<MemoryLimit>(),
            Err(BadMemoryLimit::TooMuch),
            "{text}"
        );
    }
}
