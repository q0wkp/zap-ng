// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

//! Quitting ZapNG and starting it again, for what only takes effect on a start: a plugin call
//! left for the next start, restoring the factory settings.

use std::ffi::OsString;
use std::process::Stdio;

use anyhow::{Context as _, Result};
use warpui::AppContext;
use warpui::platform::TerminationMode;

/// Waits until the process whose id is the first argument has ended, for 30 seconds at most,
/// then runs the other arguments as a command. A second ZapNG started while the first still
/// runs would hand over to it and end.
const START_AFTER_EXIT: &str = r#"i=0
while kill -0 "$1" 2>/dev/null && [ "$i" -lt 150 ]; do sleep 0.2; i=$((i + 1)); done
shift
exec "$@""#;

/// The command that starts ZapNG as this process was started.
fn start_command() -> Result<Vec<OsString>> {
    #[cfg(target_os = "macos")]
    if let Ok(bundle) = warp_core::macos::get_bundle_path() {
        // Outside an application bundle the path is the executable's directory.
        if bundle.ends_with(".app") {
            return Ok(vec!["/usr/bin/open".into(), "-n".into(), bundle.into()]);
        }
    }
    // The executable of an AppImage is in a mount that goes away with this process.
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        return Ok(vec![appimage]);
    }
    let executable = std::env::current_exe().context("can't find the running executable")?;
    let finish_update_flag = warp_cli::finish_update_flag();
    let mut command = vec![executable.into_os_string()];
    command.extend(
        std::env::args_os()
            .skip(1)
            .filter(|argument| *argument != *finish_update_flag),
    );
    Ok(command)
}

/// Starts `command` once the process `pid` has ended.
fn start_after_exit(pid: u32, command: &[OsString]) -> Result<()> {
    let mut starter = command::blocking::Command::new("/bin/sh");
    starter
        .arg("-c")
        .arg(START_AFTER_EXIT)
        .arg("sh")
        .arg(pid.to_string())
        .args(command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    starter.spawn().context("can't start /bin/sh")?;
    Ok(())
}

/// Quits ZapNG and starts it again. Should starting again not be possible, ZapNG still quits:
/// what the caller left for the next start is then done when the user opens it.
pub fn restart_app(app: &mut AppContext) {
    let started =
        start_command().and_then(|command| start_after_exit(std::process::id(), &command));
    if let Err(error) = started {
        log::warn!("ZapNG quits and has to be opened again by hand: {error:#}");
    }
    app.terminate_app(TerminationMode::ForceTerminate, None);
}

#[cfg(test)]
#[path = "restart_tests.rs"]
mod tests;
