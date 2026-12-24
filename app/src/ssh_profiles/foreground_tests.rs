// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::ffi::OsString;

use super::*;

fn command(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

#[test]
fn takes_the_arguments_of_ssh_by_any_path() {
    assert_eq!(
        ssh_args(&command(&["/usr/bin/ssh", "-p", "22", "web-1"])),
        Some(vec![
            "-p".to_string(),
            "22".to_string(),
            "web-1".to_string()
        ])
    );
    assert_eq!(ssh_args(&command(&["ssh"])), Some(Vec::new()));
}

#[test]
fn leaves_other_programs_alone() {
    assert_eq!(ssh_args(&command(&["sshd", "-D"])), None);
    assert_eq!(ssh_args(&command(&["/usr/bin/ssh-agent"])), None);
    assert_eq!(ssh_args(&command(&[])), None);
}

#[test]
fn reads_the_process_group_after_a_command_name_with_spaces() {
    assert_eq!(
        process_group_of_stat("4242 (my (odd) prog) S 4000 4242 4000 34816"),
        Some(4242)
    );
    assert_eq!(process_group_of_stat("garbage"), None);
}

fn ssh(pid: u32, parent: u32, destination: &str) -> ForegroundSsh {
    ForegroundSsh {
        pid: Pid::from_u32(pid),
        parent: Some(Pid::from_u32(parent)),
        args: vec![destination.to_string()],
    }
}

#[test]
fn the_ssh_in_front_is_not_the_one_another_ssh_started() {
    // `ssh -J jump web` runs `ssh -W` to the jump host as its child, in the same job; the
    // child's process id may be the lower one once the ids have wrapped around.
    let found = vec![ssh(120, 4000, "jump"), ssh(4000, 77, "web")];
    assert_eq!(front_ssh(found).map(|ssh| ssh.pid.as_u32()), Some(4000));
}

#[test]
fn in_a_pipeline_the_ssh_started_first_is_in_front() {
    let found = vec![ssh(31, 7, "b"), ssh(30, 7, "a")];
    assert_eq!(
        front_ssh(found).map(|ssh| ssh.args),
        Some(vec!["a".to_string()])
    );
    assert_eq!(front_ssh(Vec::new()), None);
}

#[test]
fn a_terminal_without_an_ssh_in_front_has_none_to_end() {
    // Not a terminal at all: nothing is found, and nothing is signalled.
    let file = tempfile::tempfile().expect("a temporary file");
    assert!(!end_foreground_ssh(std::os::fd::AsRawFd::as_raw_fd(&file)));
}

#[test]
fn the_ssh_in_front_of_a_terminal_is_ended_by_a_signal() {
    use std::os::unix::process::ExitStatusExt;

    // A program named ssh that only waits, as the foreground job of a terminal of its own.
    let directory = tempfile::tempdir().expect("a temporary directory");
    let program = directory.path().join("ssh");
    std::os::unix::fs::symlink("/bin/sleep", &program).expect("a link to sleep");
    let (mut master, mut terminal) = (0, 0);
    // SAFETY: openpty writes the two descriptors it opens; the other arguments may be null.
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut terminal,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(opened, 0, "a pseudo-terminal");
    let mut command = command::blocking::Command::new(&program);
    command.arg("60").stdin(std::process::Stdio::null());
    // SAFETY: between fork and exec only async-signal-safe calls are made.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() < 0 || libc::ioctl(terminal, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command.spawn().expect("the stand-in for ssh starts");
    // The child is its session's leader and so its terminal's foreground job, once it has
    // taken the terminal.
    let deadline = instant::Instant::now() + std::time::Duration::from_secs(10);
    while foreground_ssh(master).is_none() && instant::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        foreground_ssh(master).map(|ssh| ssh.pid.as_u32()),
        Some(child.id())
    );

    assert!(end_foreground_ssh(master));

    let status = child.wait().expect("the stand-in ends");
    assert_eq!(status.signal(), Some(libc::SIGTERM));
    // SAFETY: the test opened both descriptors and nothing else holds them.
    unsafe {
        libc::close(master);
        libc::close(terminal);
    }
}
