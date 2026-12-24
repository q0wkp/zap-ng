// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Support for sessions run under [zmx](https://github.com/neurosnap/zmx).
//!
//! `zmx attach` looks like any other long-running command, so nothing in the block says what is
//! running inside the session. zmx reports that with a user variable each time a client attaches.
//! Before zmx did, a program could only be found in the command that attached to the session.

use std::borrow::Cow;

use warp_core::SessionId;
use warp_terminal::shell::ShellType;

/// The user variable that zmx sets to the session's foreground process on attach.
pub const FOREGROUND_USER_VAR: &str = "zmx_foreground";

/// The user variable that zmx sets to the session's name when a client attaches or is switched
/// to it. A zmx whose client reports leaving empties it, with the two others, when the client
/// ends.
pub const SESSION_USER_VAR: &str = "zmx_session";

/// The user variable that zmx sets, after [`SESSION_USER_VAR`], to the id of the terminal's own
/// client of the session. A zmx without it switches only the session's leader.
pub const CLIENT_USER_VAR: &str = "zmx_client";

/// The user variable that zmx sets, after [`CLIENT_USER_VAR`], to what the session can be asked
/// to do for one of its clients, in words separated by spaces.
pub const FEATURES_USER_VAR: &str = "zmx_features";

/// The word of [`FEATURES_USER_VAR`] for a session that detaches one client by its id.
const DETACH_CLIENT_FEATURE: &str = "detach-client";

/// A zmx client running in the terminal, as zmx reported it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attachment {
    /// The session it is attached to.
    pub session: Option<String>,
    /// The id zmx gave it, where zmx reports one.
    pub client: Option<String>,
    /// Whether zmx detaches it alone by that id, as it reports.
    pub detaches_one_client: bool,
    /// The foreground process zmx last reported for the session.
    pub foreground: Option<String>,
    /// The shell session whose `zmx attach` block it runs in. Once the shell inside the zmx
    /// session is warpified, its own commands finish blocks of another session, and the client
    /// ends only when this session's block does.
    pub attaching_session: Option<SessionId>,
    /// The innermost SSH session open when it attached.
    pub ssh_login: Option<SessionId>,
    /// Whether the client was moved to another session since it attached. The screen is then
    /// that session's, drawn by zmx, and not what led to the attach.
    pub moved: bool,
    /// The zmx session whose shell was warpified, while the client stays attached.
    pub warpified_session: Option<String>,
    /// Whether the client has since been switched to a session whose shell is still to be
    /// warpified. The shell warpified before is joined anew when it is switched back.
    pub awaits_shell: bool,
}

/// What a bootstrap written into the shell of a zmx session leaves on the screen, and what the
/// shell it warpifies is said to come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bootstrap {
    /// Whether the client was moved to the session, whose screen zmx drew: it stays, and only
    /// the script is taken off it. After an attach the block it runs in is hidden instead.
    pub keeps_screen: bool,
    /// The command to name as the one that led to the shell, where the active block holds
    /// another: the shell of a session the client was moved from stands at its prompt there, or
    /// runs a command.
    pub command: Option<String>,
}

/// Whether the value of [`FEATURES_USER_VAR`] says that the session detaches one client.
pub fn detaches_one_client(features: &str) -> bool {
    features
        .split_whitespace()
        .any(|feature| feature == DETACH_CLIENT_FEATURE)
}

/// The environment variable that makes a zmx client pass its detach key on to the program in
/// the session.
pub const NO_DETACH_KEY_ENV: &str = "ZMX_NO_DETACH_KEY";

/// Wraps `script` into a command that any login shell hands to `sh` unchanged, and that finds a
/// zmx installed where the PATH of a non-interactive command doesn't reach. `script` must not
/// contain single quotes; what follows it becomes its positional parameters.
fn sh_command(script: &str, args: &[&str]) -> String {
    let mut command = format!(
        "sh -lc 'PATH=\"$PATH:$HOME/.local/bin:/usr/local/bin:/opt/homebrew/bin:\
         /home/linuxbrew/.linuxbrew/bin\"; {script}' sh"
    );
    for arg in args {
        command.push(' ');
        command.push_str(&shell_escape::unix::escape(Cow::Borrowed(*arg)));
    }
    command
}

/// The command that prints the names of the host's zmx sessions, one a line.
pub fn list_sessions_command() -> String {
    sh_command("ZMX_SESSION_PREFIX= zmx list --short 2>/dev/null", &[])
}

/// The names `list_sessions_command` printed.
pub fn parse_session_names(output: &str) -> Vec<String> {
    output
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The command that moves the terminal attached to the session `current` as its client `client`
/// over to `target`. Inside a session (`ZMX_SESSION` set) `zmx attach` doesn't attach: it asks
/// the session to switch the client `ZMX_CLIENT` names, which is why this can run beside the
/// terminal instead of in it. Both names are full session names, as zmx reports them, so the
/// prefix zmx would add is cleared. A zmx whose help does not list `ZMX_CLIENT` would ignore it
/// and switch the session's leader, which need not be this terminal: the command ends with
/// [`CLIENT_UNSUPPORTED_STATUS`] instead, before running it. How it failed otherwise is read by
/// [`client_request_failure`].
pub fn switch_client_command(current: &str, client: &str, target: &str) -> String {
    sh_command(
        "command -v zmx >/dev/null 2>&1 || exit 127; \
         zmx help </dev/null 2>/dev/null | grep -q ZMX_CLIENT || exit 126; \
         ZMX_SESSION=\"$1\" ZMX_CLIENT=\"$2\" ZMX_SESSION_PREFIX= zmx attach \"$3\" >/dev/null",
        &[current, client, target],
    )
}

/// The exit status of the commands below when zmx is not found on the host.
pub const NOT_INSTALLED_STATUS: i32 = 127;

/// The command that prints the host's zmx sessions with their details, one a line, as
/// [`parse_session_list`] reads them. It ends with [`NOT_INSTALLED_STATUS`] where zmx is not
/// installed. It runs outside any session, so that zmx marks none of them as the current
/// one, and with the prefix cleared, so that the names are the full ones.
pub fn list_details_command() -> String {
    sh_command(
        "command -v zmx >/dev/null 2>&1 || exit 127; unset ZMX_SESSION; \
         ZMX_SESSION_PREFIX= zmx list",
        &[],
    )
}

/// The command that prints the settings of the terminal in a zmx session, whose shell is the
/// process `shell_pid`, and then the processes of the host.
pub fn look_at_terminal_command(shell_pid: u32) -> String {
    sh_command(
        &format!(
            "set -- $(ps -o tty= -p \"$1\") && stty -a < \"/dev/$1\" && {}",
            super::warpify::foreground_shell::PROCESS_TABLE_COMMAND
        ),
        &[&shell_pid.to_string()],
    )
}

/// The command that ends the session `name` (a full name) and its clients.
pub fn kill_session_command(name: &str) -> String {
    sh_command(
        "command -v zmx >/dev/null 2>&1 || exit 127; ZMX_SESSION_PREFIX= zmx kill \"$1\"",
        &[name],
    )
}

/// The command that detaches every client from the session `name` (a full name). The
/// session goes on running.
pub fn detach_session_command(name: &str) -> String {
    sh_command(
        "command -v zmx >/dev/null 2>&1 || exit 127; \
         ZMX_SESSION=\"$1\" ZMX_SESSION_PREFIX= zmx detach",
        &[name],
    )
}

/// The command that detaches the client `client` from the session `current` (a full name), and
/// no other client. A zmx that cannot, by what its version lists, would detach them all: the
/// command ends with [`CLIENT_UNSUPPORTED_STATUS`] instead, before running it. How it failed
/// otherwise is read by [`client_request_failure`].
pub fn detach_client_command(current: &str, client: &str) -> String {
    sh_command(
        "command -v zmx >/dev/null 2>&1 || exit 127; \
         zmx version </dev/null 2>/dev/null | grep -q \"^features.*detach-client\" || exit 126; \
         ZMX_SESSION=\"$1\" ZMX_CLIENT=\"$2\" ZMX_SESSION_PREFIX= zmx detach",
        &[current, client],
    )
}

/// The exit status of a command about one client when the host's zmx knows no such request.
pub const CLIENT_UNSUPPORTED_STATUS: i32 = 126;

/// zmx's own exit status when the session has no client with the id it was given, or is gone.
const NO_SUCH_CLIENT_STATUS: i32 = 2;

/// zmx's own exit status when the session runs in a zmx too old for the request.
const SESSION_TOO_OLD_STATUS: i32 = 3;

/// Why a command about one client of a session failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientRequestFailure {
    /// zmx answered that the session has no such client.
    NoSuchClient,
    /// The host's zmx, or the one the session runs in, does not know the request.
    Unsupported,
    /// Anything else: zmx is missing or gave another error, or the host was not reached.
    Other,
}

/// Reads the exit status of a command about one client that failed; `None` where no command
/// ran.
pub fn client_request_failure(status: Option<i32>) -> ClientRequestFailure {
    match status {
        Some(NO_SUCH_CLIENT_STATUS) => ClientRequestFailure::NoSuchClient,
        Some(SESSION_TOO_OLD_STATUS | CLIENT_UNSUPPORTED_STATUS) => {
            ClientRequestFailure::Unsupported
        }
        _ => ClientRequestFailure::Other,
    }
}

/// What the user is told when the terminal's client could not be detached from the session
/// `name`; `error` is what the command said, for a failure not told apart.
pub fn detach_failure_text(name: &str, failure: ClientRequestFailure, error: &str) -> String {
    match failure {
        ClientRequestFailure::NoSuchClient => crate::t!("terminal-zmx-detach-gone", name = name),
        ClientRequestFailure::Unsupported => crate::t!("terminal-zmx-detach-unsupported"),
        ClientRequestFailure::Other => crate::t!("terminal-zmx-detach-failed", error = error),
    }
}

/// The last line of what a command wrote to its standard error, as shown to the user.
pub fn error_line(stderr: &str) -> String {
    stderr
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| crate::t!("ssh-profiles-zmx-command-failed"))
}

/// The exit status of [`move_check_command`] when the host's zmx cannot serve a PTY it is
/// given (its help has no `--pty-fd`).
pub const PTY_FD_UNSUPPORTED_STATUS: i32 = 126;

/// The command that checks that zmx can serve a PTY it is given, and prints the names of the
/// host's sessions, one a line. It ends with [`NOT_INSTALLED_STATUS`] where zmx is not
/// installed, and with [`PTY_FD_UNSUPPORTED_STATUS`] where it cannot.
pub fn move_check_command() -> String {
    sh_command(
        "command -v zmx >/dev/null 2>&1 || exit 127; \
         zmx help </dev/null 2>/dev/null | grep -q -- --pty-fd || exit 126; \
         unset ZMX_SESSION; ZMX_SESSION_PREFIX= zmx list --short 2>/dev/null; exit 0",
        &[],
    )
}

/// The command that, run with the master of a PTY as its file descriptor 3, makes the new
/// session `name` (a full name) serve that PTY with the processes already on it.
pub fn create_on_pty_command(name: &str) -> String {
    sh_command(
        "command -v zmx >/dev/null 2>&1 || exit 127; unset ZMX_SESSION; \
         ZMX_SESSION_PREFIX= zmx create --pty-fd 3 \"$1\" >/dev/null",
        &[name],
    )
}

/// The name a terminal moved into zmx gets: the program running in it (`command`, the
/// command line of the running block), else the last part of its directory `cwd`, else
/// `shell`, made into a valid name and numbered past the names in `existing`.
pub fn moved_session_name(command: Option<&str>, cwd: Option<&str>, existing: &[String]) -> String {
    let program = command.and_then(|command| {
        let mut rest = command;
        loop {
            let (word, after) = next_word(rest)?;
            if word.contains('=') && !word.starts_with('=') {
                rest = after;
                continue;
            }
            return word.rsplit('/').next().filter(|name| !name.is_empty());
        }
    });
    let directory = cwd.and_then(|cwd| cwd.trim_end_matches('/').rsplit('/').next());
    let base: String = program
        .or(directory)
        .unwrap_or("")
        .chars()
        .map(|c| {
            if c == '/' || c.is_whitespace() || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let base = if is_valid_session_name(&base) {
        base
    } else {
        "shell".to_string()
    };
    if !existing.contains(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !existing.contains(name))
        .expect("some number is unused")
}

/// A session as `zmx list` describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionInfo {
    /// The full name.
    pub name: String,
    pub pid: Option<u32>,
    /// How many clients are attached.
    pub clients: Option<u32>,
    /// When the session was created, in seconds since the Unix epoch.
    pub created: Option<i64>,
    /// The working directory of the session's shell, as a path.
    pub cwd: Option<String>,
    /// The command the session was created to run, when it was given one.
    pub command: Option<String>,
    /// The program in the foreground of the session.
    pub foreground: Option<String>,
    /// Why zmx could not reach the session, when it could not.
    pub error: Option<String>,
}

/// The sessions [`list_details_command`] printed. A line is `key=value` fields separated by
/// tabs, the current session marked by an arrow in front; fields this does not know (the
/// session's labels, the end of a task) are left out, and lines without a name are skipped.
pub fn parse_session_list(output: &str) -> Vec<SessionInfo> {
    output
        .lines()
        .filter_map(|line| {
            let line = line
                .trim_end_matches('\r')
                .trim_start_matches('\u{2192}')
                .trim_start();
            let mut session = SessionInfo::default();
            for field in line.split('\t') {
                let Some((key, value)) = field.split_once('=') else {
                    continue;
                };
                let text = || (!value.is_empty()).then(|| value.to_string());
                match key {
                    "name" => session.name = value.to_string(),
                    "pid" => session.pid = value.parse().ok(),
                    "clients" => session.clients = value.parse().ok(),
                    "created" => session.created = value.parse().ok(),
                    "cwd" => session.cwd = cwd_path(value),
                    "cmd" => session.command = text(),
                    "fg" => session.foreground = text(),
                    "err" => session.error = text(),
                    _ => {}
                }
            }
            (!session.name.is_empty()).then_some(session)
        })
        .collect()
}

/// The path of a `file://host/path` address, as zmx gives a session's working directory;
/// a plain path stays as it is.
fn cwd_path(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    let path = match value.strip_prefix("file://") {
        Some(rest) => &rest[rest.find('/').unwrap_or(rest.len())..],
        None => value,
    };
    if path.is_empty() {
        return None;
    }
    Some(
        urlencoding::decode(path)
            .map(|decoded| decoded.into_owned())
            .unwrap_or_else(|_| path.to_string()),
    )
}

/// How long ago something happened, in the largest unit that fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Age {
    /// Less than a minute.
    JustNow,
    Minutes(u64),
    Hours(u64),
    Days(u64),
}

/// How long before `now` the moment `then` was, both in seconds since the Unix epoch. A
/// moment after `now` (clocks that differ between hosts) counts as just now.
pub fn age(then: i64, now: i64) -> Age {
    let seconds = now.saturating_sub(then).max(0) as u64;
    match seconds {
        0..=59 => Age::JustNow,
        60..=3599 => Age::Minutes(seconds / 60),
        3600..=86_399 => Age::Hours(seconds / 3600),
        _ => Age::Days(seconds / 86_400),
    }
}

/// A path shown shorter: the home directory `home` becomes `~`.
pub fn short_path(path: &str, home: Option<&str>) -> String {
    match home.filter(|home| !home.is_empty() && *home != "/") {
        Some(home) => {
            let home = home.trim_end_matches('/');
            if path == home {
                "~".to_string()
            } else if let Some(rest) = path.strip_prefix(home).filter(|rest| rest.starts_with('/'))
            {
                format!("~{rest}")
            } else {
                path.to_string()
            }
        }
        None => path.to_string(),
    }
}

/// Whether `name` can be a zmx session's name: zmx makes a socket file of it.
pub fn is_valid_session_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.chars().any(char::is_control)
}

/// The shell type of a foreground process zmx reported, when it is a shell ZapNG warpifies
/// inside a zmx session: bash, zsh or fish, whose bootstrap can also take back a shell that a
/// terminal warpified before it detached. A login shell's leading `-` is ignored.
pub fn warpifiable_shell(foreground: &str) -> Option<ShellType> {
    let name = foreground.trim().trim_start_matches('-');
    let name = name.rsplit('/').next().unwrap_or(name);
    match name {
        "bash" => Some(ShellType::Bash),
        "zsh" => Some(ShellType::Zsh),
        "fish" => Some(ShellType::Fish),
        _ => None,
    }
}

/// Returns the program given to `zmx attach <session> [program...]`, if any.
pub fn attach_command(command: &str) -> Option<&str> {
    let (executable, rest) = next_word(command)?;
    if executable.rsplit('/').next() != Some("zmx") {
        return None;
    }
    let (subcommand, mut rest) = next_word(rest)?;
    if !matches!(subcommand, "a" | "attach") {
        return None;
    }
    loop {
        let (word, after_word) = next_word(rest)?;
        rest = after_word;
        if !word.starts_with('-') {
            break;
        }
    }
    let program = rest.trim();
    (!program.is_empty()).then_some(program)
}

/// Whether a command line runs `zmx attach` (or `zmx a`) in one of its commands, also after
/// variables set for it, as in `cd /srv; ZMX_SESSION_PREFIX= zmx attach dev`.
pub fn runs_attach(command: &str) -> bool {
    command.split(COMMAND_SEPARATORS).any(is_attach)
}

/// Whether the last command of a command line is a `zmx attach`, so that nothing of the line
/// runs in the terminal once the client has ended.
pub fn ends_in_attach(command: &str) -> bool {
    command
        .trim_end()
        .rsplit(COMMAND_SEPARATORS)
        .next()
        .is_some_and(is_attach)
}

/// What separates the commands of a line, for the two above.
const COMMAND_SEPARATORS: [char; 4] = [';', '&', '|', '\n'];

/// Whether one command, after the variables set for it, is `zmx attach` (or `zmx a`).
fn is_attach(command: &str) -> bool {
    let mut word = next_word(command);
    while let Some((first, after)) = word {
        if first.contains('=') && !first.starts_with('=') {
            word = next_word(after);
        } else {
            break;
        }
    }
    let Some((executable, after)) = word else {
        return false;
    };
    executable.rsplit('/').next() == Some("zmx")
        && next_word(after).is_some_and(|(sub, _)| matches!(sub, "a" | "attach"))
}

/// Whether a command line runs `ssh` (or a program that keeps one running): what a program in
/// that terminal reports can come from another host. Any word of the line counts, so that
/// `sshpass -e ssh db` and `TERM=xterm ssh db` do.
pub fn runs_ssh(command: &str) -> bool {
    command
        .split(COMMAND_SEPARATORS)
        .flat_map(str::split_whitespace)
        .any(|word| matches!(word.rsplit('/').next(), Some("ssh" | "autossh" | "mosh")))
}

/// Whether a command line is one shell ZapNG warpifies and nothing else, as `bash` or
/// `/bin/zsh -l` is: a line that starts another shell of the same user on the same host.
pub fn runs_only_a_shell(command: &str) -> bool {
    if command.contains([';', '&', '|', '\n', '<', '>', '$', '`', '(']) {
        return false;
    }
    let Some((executable, arguments)) = next_word(command) else {
        return false;
    };
    // An option leaves the shell a shell; a word is a script or a command for it to run.
    warpifiable_shell(executable).is_some()
        && !executable.starts_with('-')
        && arguments
            .split_whitespace()
            .all(|argument| argument.starts_with('-') && argument != "-c")
}

fn next_word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    if text.is_empty() {
        return None;
    }
    Some(text.split_once(char::is_whitespace).unwrap_or((text, "")))
}

#[cfg(test)]
#[path = "zmx_tests.rs"]
mod tests;
