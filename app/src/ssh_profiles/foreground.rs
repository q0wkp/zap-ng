// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What a terminal's shell runs in the foreground, read from the system: the ssh among the
//! processes of the foreground job, with the arguments it was really given, and the mode of
//! the terminal, which tells whether that ssh is still asking for a password.

use std::ffi::OsString;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// The arguments after `ssh` of the ssh in the foreground job of the terminal whose
/// pseudo-terminal is `fd`, the first one found; `None` when the job runs none.
pub fn foreground_ssh_args(fd: i32) -> Option<Vec<String>> {
    foreground_ssh(fd).map(|ssh| ssh.args)
}

/// Ends the ssh in the foreground job of the terminal whose pseudo-terminal is `fd` by a
/// signal to its process, and says whether there was one to end. Nothing passes through the
/// terminal, so a program that runs in the session reads none of it.
pub fn end_foreground_ssh(fd: i32) -> bool {
    let Some(ssh) = foreground_ssh(fd) else {
        return false;
    };
    // SAFETY: kill only sends a signal. ssh restores the terminal's mode and exits on it,
    // as it does when its connection is lost.
    unsafe { libc::kill(ssh.pid.as_u32() as libc::pid_t, libc::SIGTERM) == 0 }
}

/// An ssh among the processes of a terminal's foreground job.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ForegroundSsh {
    pid: Pid,
    parent: Option<Pid>,
    /// The arguments after `ssh`.
    args: Vec<String>,
}

/// The ssh in the foreground job of the terminal whose pseudo-terminal is `fd`.
fn foreground_ssh(fd: i32) -> Option<ForegroundSsh> {
    // SAFETY: tcgetpgrp only reads the terminal's foreground process group.
    let group = unsafe { libc::tcgetpgrp(fd) };
    if group <= 0 {
        return None;
    }
    let members: Vec<Pid> = group_members(group)
        .into_iter()
        .map(|pid| Pid::from_u32(pid as u32))
        .collect();
    if members.is_empty() {
        return None;
    }
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&members),
        false,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    let found = members
        .iter()
        .filter_map(|pid| {
            let process = system.process(*pid)?;
            ssh_args(process.cmd()).map(|args| ForegroundSsh {
                pid: *pid,
                parent: process.parent(),
                args,
            })
        })
        .collect();
    front_ssh(found)
}

/// The ssh the user's session runs in, of those in one job: not one another of them
/// started (the connection to a jump host is an ssh's own child), and in a pipeline the
/// one started first.
fn front_ssh(mut found: Vec<ForegroundSsh>) -> Option<ForegroundSsh> {
    let pids: Vec<Pid> = found.iter().map(|ssh| ssh.pid).collect();
    found.sort_by_key(|ssh| {
        let started_by_another = ssh.parent.is_some_and(|parent| pids.contains(&parent));
        (started_by_another, ssh.pid)
    });
    found.into_iter().next()
}

/// The arguments after the program of `command`, when the program is ssh.
fn ssh_args(command: &[OsString]) -> Option<Vec<String>> {
    let (program, args) = command.split_first()?;
    let program = program.to_string_lossy();
    let name = program.rsplit('/').next().unwrap_or(&program);
    (name == "ssh").then(|| {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    })
}

/// The processes of the process group `group`.
#[cfg(target_os = "macos")]
fn group_members(group: i32) -> Vec<i32> {
    let mut pids = vec![0 as libc::pid_t; 256];
    let size = (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int;
    // SAFETY: the buffer holds `size` bytes; the call writes no more than that.
    let result = unsafe { libc::proc_listpgrppids(group, pids.as_mut_ptr().cast(), size) };
    if result <= 0 {
        return Vec::new();
    }
    // What the call returns has been a count of processes in some releases of macOS and of
    // bytes in others: the slots it did not fill stay zero.
    pids.into_iter().filter(|pid| *pid > 0).collect()
}

/// The processes of the process group `group`.
#[cfg(not(target_os = "macos"))]
fn group_members(group: i32) -> Vec<i32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .filter(|pid| {
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|stat| process_group_of_stat(&stat))
                == Some(group)
        })
        .collect()
}

/// The process group in a line of `/proc/<pid>/stat`: the fifth field, counted after the
/// command name in parentheses, which may itself hold spaces and parentheses.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn process_group_of_stat(stat: &str) -> Option<i32> {
    let after_name = &stat[stat.rfind(')')? + 1..];
    after_name.split_whitespace().nth(2)?.parse().ok()
}

/// How the terminal whose pseudo-terminal is `fd` treats what is typed now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalMode {
    /// Typed characters are shown: off while a password is read.
    pub echo: bool,
    /// Input is read a line at a time: off once a program such as ssh with a remote
    /// terminal takes every key itself.
    pub canonical: bool,
    /// A job of the shell's runs in the foreground, not the shell itself, which may keep
    /// the terminal in its own mode while it reads a command line.
    pub job_in_foreground: bool,
}

/// The mode of the terminal whose pseudo-terminal is `fd`.
pub fn terminal_mode(fd: i32) -> Option<TerminalMode> {
    use nix::sys::termios::{LocalFlags, tcgetattr};
    let termios = tcgetattr(fd).ok()?;
    // SAFETY: both only read the terminal's foreground group and session.
    let (group, shell) = unsafe { (libc::tcgetpgrp(fd), libc::tcgetsid(fd)) };
    Some(TerminalMode {
        echo: termios.local_flags.contains(LocalFlags::ECHO),
        canonical: termios.local_flags.contains(LocalFlags::ICANON),
        job_in_foreground: group > 0 && group != shell,
    })
}

#[cfg(test)]
#[path = "foreground_tests.rs"]
mod tests;
