// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The SSH extension for another user of the host than the one who logged in: the user of a
//! shell entered with `su` or `sudo -s`. That user has an install of its own, in its own
//! home directory, as the user of a new SSH connection has. It is checked and installed by
//! commands run in that user's shell, since nothing else on the connection has the user's
//! rights, and installed as a copy of the login user's install, which the login user stages
//! in a directory of its own under `/tmp` for the other user to read.

use std::path::Path;
use std::time::Duration;

use ::remote_server::setup::{BUNDLED_RESOURCES_DIR_NAME, remote_server_binary, remote_server_dir};

/// What [`check_script`] finds of the extension in the user's home directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    /// The extension of this build's version is there and runs.
    Present,
    /// An install is there, of another version: it is brought up to date without asking.
    Outdated,
    /// Nothing is installed.
    Missing,
}

const MARKER: &str = "ZAPNG_EXT=";
const SUM_MARKER: &str = "ZAPNG_SUM=";

/// How long the login user's copy into the staging directory may take.
const STAGE_TIMEOUT: Duration = Duration::from_secs(120);

/// The home directory of the user a shell runs as. `~` and `$HOME` are not it after
/// `sudo -s`, which keeps those of the user it came from.
const OWN_HOME: &str = r#"H=$(eval "echo ~$(id -un)")"#;

/// A path of the login user's install, relative to a home directory.
fn in_home(path: String) -> String {
    path.strip_prefix("~/").map(str::to_owned).unwrap_or(path)
}

/// Wraps a POSIX script for a shell of any kind to run.
fn for_any_shell(script: &str) -> String {
    format!("sh -c {}", shell_words::quote(script))
}

/// A new staging directory's path.
pub fn new_stage_dir() -> String {
    format!("/tmp/zap-ng-stage-{}", uuid::Uuid::new_v4().simple())
}

/// The command that, run in the user's shell, says what is installed for that user.
pub fn check_script() -> String {
    let dir = in_home(remote_server_dir());
    let binary = in_home(remote_server_binary());
    for_any_shell(&format!(
        r#"{OWN_HOME}; d="$H/{dir}"; b="$H/{binary}"
if [ -x "$b" ] && HOME="$H" "$b" --version >/dev/null 2>&1; then echo {MARKER}present
elif find "$d" -mindepth 1 -maxdepth 1 ! -name '.install.*' 2>/dev/null | grep -q .; then echo {MARKER}outdated
else echo {MARKER}missing; fi"#
    ))
}

/// Reads the output of [`check_script`].
pub fn parse_check(output: &str) -> Option<Install> {
    let state = output
        .lines()
        .find_map(|line| line.trim().strip_prefix(MARKER))?;
    match state {
        "present" => Some(Install::Present),
        "outdated" => Some(Install::Outdated),
        "missing" => Some(Install::Missing),
        _ => None,
    }
}

/// Run as the login user: copies that user's install into `stage_dir`, which must not
/// exist, for the other user to read, and prints the checksum of the binary.
fn stage_script(stage_dir: &str) -> String {
    let dir = in_home(remote_server_dir());
    let binary = in_home(remote_server_binary());
    let stage_dir = shell_words::quote(stage_dir);
    format!(
        r#"set -e
i="$HOME/{dir}"; d={stage_dir}
mkdir -m 711 "$d"
cp "$HOME/{binary}" "$d/server"
chmod 755 "$d/server"
if [ -d "$i/{BUNDLED_RESOURCES_DIR_NAME}" ]; then
  cp -R "$i/{BUNDLED_RESOURCES_DIR_NAME}" "$d/resources"
  chmod -R a+rX "$d/resources"
fi
printf '{SUM_MARKER}%s\n' "$(cksum < "$d/server")"
"#
    )
}

/// Stages the login user's install over the SSH connection at `control_socket`, and
/// returns the checksum of the staged binary.
pub async fn stage(control_socket: &Path, stage_dir: &str) -> anyhow::Result<String> {
    let output = ::remote_server::ssh::run_ssh_script(
        control_socket,
        &stage_script(stage_dir),
        STAGE_TIMEOUT,
    )
    .await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .find_map(|line| line.trim().strip_prefix(SUM_MARKER))
        .filter(|sum| output.status.success() && !sum.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            anyhow::anyhow!(
                "staging the extension failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )
        })
}

/// Removes the staging directory.
pub async fn unstage(control_socket: &Path, stage_dir: &str) {
    let command = format!("rm -rf {}", shell_words::quote(stage_dir));
    if let Err(error) =
        ::remote_server::ssh::run_ssh_command(control_socket, &command, STAGE_TIMEOUT).await
    {
        log::warn!("Could not remove {stage_dir} on the host: {error}");
    }
}

/// The command that, run in the user's shell, installs what `stage_dir` holds into that
/// user's home directory, once the binary's checksum is `sum`.
pub fn install_script(stage_dir: &str, sum: &str) -> String {
    let dir = in_home(remote_server_dir());
    let binary = in_home(remote_server_binary());
    let stage_dir = shell_words::quote(stage_dir);
    let sum = shell_words::quote(sum);
    for_any_shell(&format!(
        r#"set -e
{OWN_HOME}; i="$H/{dir}"; d={stage_dir}
mkdir -p "$i"
t=$(mktemp -d "$i/.install.XXXXXX")
cp "$d/server" "$t/server"
if [ "$(cksum < "$t/server")" != {sum} ]; then rm -rf "$t"; echo {MARKER}corrupt; exit 1; fi
chmod 755 "$t/server"
if [ -d "$d/resources" ]; then
  cp -R "$d/resources" "$t/resources"
  rm -rf "$i/{BUNDLED_RESOURCES_DIR_NAME}"
  mv "$t/resources" "$i/{BUNDLED_RESOURCES_DIR_NAME}"
fi
mv "$t/server" "$H/{binary}"
rm -rf "$t"
echo {MARKER}installed"#
    ))
}

/// Whether the output of [`install_script`] says the install is in place.
pub fn installed(output: &str) -> bool {
    output
        .lines()
        .any(|line| line.trim().strip_prefix(MARKER) == Some("installed"))
}

/// The command that, run in the user's shell, starts that user's proxy from its own
/// install and has it speak through the relay at `socket`. The shell goes on at once: the
/// proxy leaves its session, and nothing of it is left open for the shell to wait on.
pub fn proxy_command(identity_key: &str, socket: &str) -> String {
    let binary = in_home(remote_server_binary());
    let script = format!(
        r#"{OWN_HOME}; HOME="$H" exec "$H/{binary}" remote-server-proxy --identity-key {} --via {}"#,
        shell_words::quote(identity_key),
        shell_words::quote(socket)
    );
    format!("{} </dev/null >/dev/null 2>&1 &", for_any_shell(&script))
}

#[cfg(test)]
#[path = "other_user_tests.rs"]
mod tests;
