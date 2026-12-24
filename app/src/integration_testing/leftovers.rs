// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What a test run puts on the computer beside its own process, and its removal: the
//! directories it makes, the sshd, the SSH extension and the zmx sessions that run out of them.
//!
//! A run writes each directory down in a record of its own in the temporary directory,
//! before it puts anything in it. [`remove_this_run`] removes them when the test ends, also
//! when its limit ends it, where it runs on another thread than the main one. A run that
//! can no longer do it (a crash, a kill) leaves its record, and [`remove_dead_runs`]
//! removes what it names, when the next test starts or when the test binary is asked to.
//!
//! Only what a record names is touched. Whether a record's run is still alive is told by a
//! lock it holds on the record, which the system releases however the run ends. A recorded
//! directory is removed only while it is the very one the run made, told by its inode; an
//! sshd is ended by the process id in its directory, once that process is seen to run on
//! that directory's configuration; a zmx session is ended only when its socket is in the
//! directory's `zmx`, with `ZMX_DIR` naming it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, FileTypeExt as _, MetadataExt as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use command::blocking::Command;
use instant::Instant;
use nix::sys::signal::{Signal, kill};
use nix::unistd::{Pid, User, getuid};

const RECORD_PREFIX: &str = "zap-ng-test-run-";
const RECORD_SUFFIX: &str = ".record";

/// The home of the sessions of a test's sshd, in its directory, where they do not get the
/// user's.
pub const HOST_HOME: &str = "home";

/// How long each command that ends something is given.
const COMMAND_WITHIN: Duration = Duration::from_secs(5);

/// How long ended zmx sessions are given to close their sockets, and a directory to become
/// free of what is still written into it.
const GONE_WITHIN: Duration = Duration::from_secs(3);
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// The record of a run, locked for as long as the run lives.
struct Record {
    path: PathBuf,
    _lock: File,
}

static THIS_RUN: OnceLock<Record> = OnceLock::new();

/// Opens this run's record, and has what it names removed when the test ends. Returns
/// without one, and says so, when it cannot be made: the test runs all the same.
pub fn start_run() {
    match Record::create_in(&std::env::temp_dir()) {
        Ok(record) => {
            if THIS_RUN.set(record).is_ok() {
                warpui::integration::at_test_end(remove_this_run);
            }
        }
        Err(error) => eprintln!("could not record what this test run makes: {error}"),
    }
}

/// Makes `directory` and writes it down as this run's.
pub fn make_directory(directory: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    record_directory(directory);
    Ok(())
}

/// Makes a `ZMX_DIR` for this run, in a directory of its own named after `name`, and returns
/// it. The sessions in it are ended with the run. It is not under the test's home, whose path
/// is too long for the sockets zmx makes.
pub fn make_zmx_dir(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("zap-ng-{name}-{}", std::process::id()));
    make_directory(&directory).expect("the directory of the test's zmx can be made");
    directory.join("zmx")
}

/// Writes `directory`, which exists, down as this run's: it is removed with what runs out of
/// it.
pub fn record_directory(directory: &Path) {
    let Some(record) = THIS_RUN.get() else {
        return;
    };
    if let Err(error) = record.add(directory) {
        eprintln!(
            "could not record {} as this test run's: {error}",
            directory.display()
        );
    }
}

/// Removes what this run made. It may run on any thread, more than once and beside itself.
fn remove_this_run() {
    if let Some(record) = THIS_RUN.get() {
        // Its own sshd needs no look at what the process is: this run started it, and an
        // sshd that ends takes its process id file along.
        remove_recorded(&record.path, false);
    }
}

/// Removes what runs that no longer live left behind. False when something is still there.
pub fn remove_dead_runs() -> bool {
    remove_dead_runs_in(&std::env::temp_dir())
}

fn remove_dead_runs_in(parent: &Path) -> bool {
    let Ok(entries) = fs::read_dir(parent) else {
        return true;
    };
    let mut all_gone = true;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(RECORD_PREFIX) || !name.ends_with(RECORD_SUFFIX) {
            continue;
        }
        let path = entry.path();
        // The temporary directory may be everyone's: a record is followed only when it is a
        // file, not a link, of the user's own.
        let ours = fs::symlink_metadata(&path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.uid() == getuid().as_raw());
        let Some(lock) = ours.then(|| File::open(&path).ok()).flatten() else {
            continue;
        };
        // Its run is alive, or another process is removing what it left.
        if lock.try_lock().is_err() {
            continue;
        }
        eprintln!("removing what an ended test run left ({name})");
        all_gone &= remove_recorded(&path, true);
    }
    all_gone
}

impl Record {
    fn create_in(parent: &Path) -> io::Result<Self> {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let name = format!(
            "{RECORD_PREFIX}{}-{}",
            std::process::id(),
            started.as_nanos()
        );
        let path = parent.join(format!("{name}{RECORD_SUFFIX}"));
        // It gets its name once it is locked, so that no other process ever finds it
        // unlocked while this one lives.
        let unlocked = parent.join(name);
        let lock = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&unlocked)?;
        let locked = lock.lock().and_then(|()| fs::rename(&unlocked, &path));
        if let Err(error) = locked {
            let _ = fs::remove_file(&unlocked);
            return Err(error);
        }
        Ok(Self { path, _lock: lock })
    }

    fn add(&self, directory: &Path) -> io::Result<()> {
        // As it was given, not with its links resolved: the sshd's command line names it so,
        // and a longer path may not leave room for the names of zmx's sockets.
        let directory = std::path::absolute(directory)?;
        let refused = |why: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, why.to_owned()));
        let resolved = directory.canonicalize()?;
        if users_home().is_none_or(|home| home.starts_with(&resolved)) {
            return refused("it holds the user's home");
        }
        let Some(path) = directory.to_str().filter(|path| !path.contains('\n')) else {
            return refused("its path cannot be written on a line");
        };
        let metadata = fs::symlink_metadata(&directory)?;
        let line = format!("{} {} {path}\n", metadata.dev(), metadata.ino());
        // Not created again: a record that is gone belongs to a run that is over.
        OpenOptions::new()
            .append(true)
            .open(&self.path)?
            .write_all(line.as_bytes())
    }
}

/// The user's home as the system knows it: a running test's `HOME` is one of its directories.
fn users_home() -> Option<PathBuf> {
    let user = User::from_uid(getuid()).ok().flatten()?;
    Some(user.dir.canonicalize().unwrap_or(user.dir))
}

/// Removes the directories the record at `path` names and, once all are gone, the record.
/// False, saying what is left, when one is still there: the record then stays for the next
/// time.
fn remove_recorded(path: &Path, of_dead_run: bool) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return true;
    };
    let mut all_gone = true;
    for directory in text.lines().filter_map(recorded_directory) {
        if let Err(error) = remove_directory(&directory, of_dead_run) {
            eprintln!("the test's {} is left: {error}", directory.display());
            all_gone = false;
        }
    }
    if all_gone {
        let _ = fs::remove_file(path);
    }
    all_gone
}

/// The directory a line of a record names, while it is still the one the run made.
fn recorded_directory(line: &str) -> Option<PathBuf> {
    let mut fields = line.splitn(3, ' ');
    let device: u64 = fields.next()?.parse().ok()?;
    let inode: u64 = fields.next()?.parse().ok()?;
    let directory = PathBuf::from(fields.next()?);
    let metadata = fs::symlink_metadata(&directory).ok()?;
    (metadata.is_dir() && metadata.dev() == device && metadata.ino() == inode).then_some(directory)
}

fn remove_directory(directory: &Path, of_dead_run: bool) -> io::Result<()> {
    end_zmx_sessions(&directory.join("zmx"))?;
    end_sshd(directory, of_dead_run)?;
    end_ssh_extensions(directory)?;
    let deadline = Instant::now() + GONE_WITHIN;
    loop {
        match fs::remove_dir_all(directory) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            // What is ending, or the app itself, may still have written a file into it.
            Err(_) if Instant::now() < deadline => std::thread::sleep(LOOK_EVERY),
            Err(error) => return Err(error),
        }
    }
}

/// Ends the sshd that keeps its process id in `directory`, with the connections it serves:
/// that ends every ssh still connected, also one that outlived the application.
fn end_sshd(directory: &Path, of_dead_run: bool) -> io::Result<()> {
    let Ok(pid) = fs::read_to_string(directory.join("sshd.pid")) else {
        return Ok(());
    };
    let Some(pid) = pid.trim().parse().ok().filter(|pid: &i32| *pid > 1) else {
        return Ok(());
    };
    // The process id may have been given to another process since the run ended.
    if of_dead_run && !runs_on(pid, &directory.join("sshd_config")) {
        return Ok(());
    }
    run_within(Command::new("pkill").args(["-P", &pid.to_string()]))?;
    match kill(Pid::from_raw(pid), Signal::SIGTERM) {
        Ok(()) | Err(nix::errno::Errno::ESRCH) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Ends the SSH extension's daemons that were started in the home of the sshd's sessions, which
/// outlive the connections they serve: each has its process id in a directory of its own.
fn end_ssh_extensions(directory: &Path) -> io::Result<()> {
    let home = directory.join(HOST_HOME);
    let installed = remote_server::setup::remote_server_dir();
    let Ok(entries) = fs::read_dir(home.join(installed.trim_start_matches("~/"))) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let pid_file = entry.path().join(remote_server::setup::daemon_pid_name());
        let pid = fs::read_to_string(pid_file)
            .ok()
            .and_then(|pid| pid.trim().parse().ok())
            .filter(|pid: &i32| *pid > 1);
        // The process id may have been given to another process since.
        if let Some(pid) = pid.filter(|pid| runs_on(*pid, &home)) {
            match kill(Pid::from_raw(pid), Signal::SIGTERM) {
                Ok(()) | Err(nix::errno::Errno::ESRCH) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(())
}

/// Whether the command line of the process `pid` names `path` or a file under it. An sshd keeps the
/// command it was started with, and so its configuration, in the title it gives itself.
fn runs_on(pid: i32, path: &Path) -> bool {
    Command::new("ps")
        .args(["-ww", "-o", "args=", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|output| {
            String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .any(|word| Path::new(word).starts_with(path))
        })
}

/// Ends the zmx sessions whose sockets are in `zmx_dir`. Fails when one still answers.
fn end_zmx_sessions(zmx_dir: &Path) -> io::Result<()> {
    let names = live_sockets(zmx_dir);
    if names.is_empty() {
        return Ok(());
    }
    let zmx = super::ssh_profiles::test_zmx()
        .ok_or_else(|| io::Error::other("no zmx on the PATH ends its zmx sessions"))?;
    run_within(
        Command::new(zmx)
            .arg("kill")
            .args(&names)
            .env("ZMX_DIR", zmx_dir)
            .env("ZMX_SESSION_PREFIX", "")
            .env_remove("ZMX_SESSION"),
    )?;
    let deadline = Instant::now() + GONE_WITHIN;
    loop {
        let left = live_sockets(zmx_dir);
        if left.is_empty() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            let error = format!("its zmx sessions {left:?} still run");
            return Err(io::Error::other(error));
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// The names of the sockets in `directory` that something still listens on.
fn live_sockets(directory: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_socket()))
        .filter(|entry| UnixStream::connect(entry.path()).is_ok())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// Runs `command`, whatever its status, and ends it when it takes too long.
fn run_within(command: &mut Command) -> io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + COMMAND_WITHIN;
    while child.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

#[cfg(test)]
#[path = "leftovers_tests.rs"]
mod tests;
