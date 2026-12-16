// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only
// Modified by q0wkp in 2026: renamed the Warp and Zap names to ZapNG; the safe_* macros use only the safe message, since Warp's Dev and Local channels, which used the full one, were removed.

/// Safe Logger for sensitive info messages
///
/// Includes two log messages, labeled `safe:` and `full:`. Only the safe one is logged; the full
/// one is type-checked but never formatted, which keeps the values it names in use.
#[macro_export]
macro_rules! safe_info {
    (safe: ($($safe_arg:tt)+), full: ($($full_arg:tt)+)) => ({
        let _ = || log::info!($($full_arg)+);
        log::info!($($safe_arg)+)
    })
}

/// Safe Logger for sensitive warning messages
///
/// Includes two log messages, labeled `safe:` and `full:`. Only the safe one is logged; the full
/// one is type-checked but never formatted, which keeps the values it names in use.
#[macro_export]
macro_rules! safe_warn {
    (safe: ($($safe_arg:tt)+), full: ($($full_arg:tt)+)) => ({
        let _ = || log::warn!($($full_arg)+);
        log::warn!($($safe_arg)+)
    })
}

/// Safe Logger for sensitive error messages
///
/// Includes two log messages, labeled `safe:` and `full:`. Only the safe one is logged; the full
/// one is type-checked but never formatted, which keeps the values it names in use.
#[macro_export]
macro_rules! safe_error {
    (safe: ($($safe_arg:tt)+), full: ($($full_arg:tt)+)) => ({
        let _ = || log::error!($($full_arg)+);
        log::error!($($safe_arg)+)
    })
}

/// Safe Logger for sensitive debug messages. Debug messages are generally not
/// logged at all in release channels, but could be enabled if a user sets
/// the `RUST_LOG` environment variable.
///
/// Includes two log messages, labeled `safe:` and `full:`. Only the safe one is logged; the full
/// one is type-checked but never formatted, which keeps the values it names in use.
#[macro_export]
macro_rules! safe_debug {
    (safe: ($($safe_arg:tt)+), full: ($($full_arg:tt)+)) => ({
        let _ = || log::debug!($($full_arg)+);
        log::debug!($($safe_arg)+)
    })
}

/// Safe `anyhow::Error` builder for sensitive error messages.
///
/// Includes two error messages, labeled `safe:` and `full:`. Only the safe one is used; the full
/// one is type-checked but never formatted, which keeps the values it names in use.
#[macro_export]
macro_rules! safe_anyhow {
    (safe: ($($safe_arg:tt)+), full: ($($full_arg:tt)+)) => ({
        let _ = || anyhow::anyhow!($($full_arg)+);
        anyhow::anyhow!($($safe_arg)+)
    })
}

/// Safe `eprint!` for sensitive error messages.
///
/// Includes two error messages, labeled `safe:` and `full:`. Only the safe one is used; the full
/// one is type-checked but never formatted, which keeps the values it names in use.
/// The safe message will only be printed if it is not empty.
/// This macro is mostly useful for the SDK, where access to the debug log is limited.
#[macro_export]
macro_rules! safe_eprintln {
    (safe: ($($safe_arg:tt)*), full: ($($full_arg:tt)+)) => ({
        let _ = || eprintln!($($full_arg)+);
        if !stringify!($($safe_arg)*).trim().is_empty() {
            eprintln!($($safe_arg)*)
        }
    })
}
