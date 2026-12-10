// SPDX-FileCopyrightText: Copyright (C) 2020-2026 Denver Technologies, Inc.
// SPDX-FileCopyrightText: 2026 The Zap Authors (https://github.com/zerx-lab/zap)
// SPDX-FileCopyrightText: 2026 Tianyu (Sky) Lu
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

fn shell_starter(shell_type: ShellType, shell_path: &str) -> DirectShellStarter {
    DirectShellStarter::new_for_test(shell_type, PathBuf::from(shell_path), Vec::new())
}

fn env_value(command: &Command, key: &str) -> Option<Option<String>> {
    command
        .get_envs()
        .find(|(env_key, _)| *env_key == std::ffi::OsStr::new(key))
        .map(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()))
}

#[test]
fn host_bash_command_sets_history_size_sentinels() {
    let command = build_host_shell_command(
        shell_starter(ShellType::Bash, "/bin/bash"),
        None,
        HashMap::new(),
        None,
        false,
        false,
        false,
        false,
        true,
    );

    assert_eq!(
        env_value(&command, "HISTFILESIZE"),
        Some(Some(BASH_HISTORY_SIZE_SENTINEL.to_owned()))
    );
    assert_eq!(
        env_value(&command, "HISTSIZE"),
        Some(Some(BASH_HISTORY_SIZE_SENTINEL.to_owned()))
    );
    assert_eq!(
        env_value(&command, "WARP_INITIAL_HISTFILESIZE"),
        Some(Some(BASH_HISTORY_SIZE_SENTINEL.to_owned()))
    );
    assert_eq!(
        env_value(&command, "WARP_INITIAL_HISTSIZE"),
        Some(Some(BASH_HISTORY_SIZE_SENTINEL.to_owned()))
    );
}

#[test]
fn host_non_bash_command_does_not_set_history_size_sentinels() {
    let command = build_host_shell_command(
        shell_starter(ShellType::Zsh, "/bin/zsh"),
        None,
        HashMap::new(),
        None,
        false,
        false,
        false,
        false,
        true,
    );

    assert_eq!(env_value(&command, "HISTFILESIZE"), None);
    assert_eq!(env_value(&command, "HISTSIZE"), None);
    assert_eq!(env_value(&command, "WARP_INITIAL_HISTFILESIZE"), None);
    assert_eq!(env_value(&command, "WARP_INITIAL_HISTSIZE"), None);
}

#[test]
fn docker_sandbox_command_sets_history_size_sentinels() {
    let docker_starter =
        DockerSandboxShellStarter::new(shell_starter(ShellType::Bash, "sbx"), None);
    let command = build_docker_sandbox_command(
        &docker_starter,
        None,
        HashMap::new(),
        false,
        false,
        false,
        false,
        true,
    );

    assert_eq!(
        env_value(&command, "HISTFILESIZE"),
        Some(Some(BASH_HISTORY_SIZE_SENTINEL.to_owned()))
    );
    assert_eq!(
        env_value(&command, "HISTSIZE"),
        Some(Some(BASH_HISTORY_SIZE_SENTINEL.to_owned()))
    );
    assert_eq!(
        env_value(&command, "WARP_INITIAL_HISTFILESIZE"),
        Some(Some(BASH_HISTORY_SIZE_SENTINEL.to_owned()))
    );
    assert_eq!(
        env_value(&command, "WARP_INITIAL_HISTSIZE"),
        Some(Some(BASH_HISTORY_SIZE_SENTINEL.to_owned()))
    );
}

#[test]
fn spawn_reports_missing_executable_when_closing_fds() {
    let command = Command::new("/nonexistent/warp-test-shell");
    let size = SizeInfo::new_without_font_metrics(24, 80);

    let err = match spawn_command_in_pty(command, &size, true) {
        Ok(_) => panic!("spawning a missing executable should fail"),
        Err(err) => err,
    };

    assert_eq!(
        err.downcast_ref::<io::Error>().map(io::Error::kind),
        Some(io::ErrorKind::NotFound)
    );
}

#[test]
fn spawn_does_not_pass_other_fds_to_the_child_when_closing_fds() {
    // A duplicated descriptor is inherited by child processes, since
    // FD_CLOEXEC is not shared across duplicates.
    let file = File::open("/dev/null").expect("open /dev/null");
    let inherited = unsafe { File::from_raw_fd(libc::dup(file.as_raw_fd())) };

    let mut command = Command::new("/bin/sh");
    command.arg("-c").arg(format!(
        "test ! -e /dev/fd/{inherited_fd}",
        inherited_fd = inherited.as_raw_fd()
    ));
    let size = SizeInfo::new_without_font_metrics(24, 80);

    let mut spawned = match spawn_command_in_pty(command, &size, true) {
        Ok(spawned) => spawned,
        Err(err) => panic!("spawning /bin/sh should succeed: {err:#}"),
    };
    let _leader = unsafe { File::from_raw_fd(spawned.result.leader_fd) };

    let status = spawned.child.wait().expect("wait for the child");
    assert!(status.success());
}

/// The descriptors of this process that are PTY leaders.
#[cfg(target_os = "linux")]
fn open_pty_leader_fds() -> std::collections::HashSet<RawFd> {
    std::fs::read_dir("/proc/self/fd")
        .expect("read /proc/self/fd")
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let target = std::fs::read_link(entry.path()).ok()?;
            if target != Path::new("/dev/ptmx") && target != Path::new("/dev/pts/ptmx") {
                return None;
            }
            entry.file_name().to_str()?.parse().ok()
        })
        .collect()
}

#[cfg(target_os = "linux")]
#[test]
fn failed_spawn_closes_the_pty_leader() {
    const ATTEMPTS: usize = 32;
    let size = SizeInfo::new_without_font_metrics(24, 80);
    let before = open_pty_leader_fds();

    for _ in 0..ATTEMPTS {
        let command = Command::new("/nonexistent/warp-test-shell");
        assert!(spawn_command_in_pty(command, &size, false).is_err());
    }

    // Other tests may hold PTYs of their own while this one runs, so only
    // require that the failed spawns didn't each leave a leader behind.
    let leaked = open_pty_leader_fds().difference(&before).count();
    assert!(
        leaked < ATTEMPTS,
        "{leaked} PTY leaders left open after {ATTEMPTS} failed spawns"
    );
}
