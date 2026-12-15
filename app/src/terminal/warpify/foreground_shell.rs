// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Which program reads what is typed into a terminal, told from the system's process table:
//! the leader of the terminal's foreground job, followed through the programs that give
//! their child a terminal of its own (`sudo`, `script`). A subshell is Warpified without
//! asking only when that program is a shell, since Warpifying types a script.

use std::collections::{HashMap, HashSet};

/// Lists every process with its parent, its process group, the foreground group of its
/// terminal, the terminal and the program. The same line works on Linux and macOS, on this
/// machine and on a host.
pub const PROCESS_TABLE_COMMAND: &str = "ps -A -o pid=,ppid=,pgid=,tpgid=,tty=,comm=";

/// The shells whose subshells can be Warpified.
const SHELLS: [&str; 3] = ["bash", "zsh", "fish"];

/// Programs that hand the terminal to a shell the process table does not show: one in a
/// container or on another host.
const RELAYS: [&str; 3] = ["docker", "podman", "ssh"];

/// How many terminals inside one another are followed.
const MAX_NESTED_TERMINALS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Process {
    pid: i32,
    parent: i32,
    group: i32,
    foreground_group: i32,
    terminal: Option<String>,
    name: String,
}

/// The processes of a system, as [`PROCESS_TABLE_COMMAND`] printed them.
#[derive(Debug, Default)]
pub struct ProcessTable {
    processes: Vec<Process>,
}

/// The program that reads what is typed into a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForegroundProgram {
    /// A shell, alone in the foreground job. `on_given_terminal` is false when it runs on a
    /// terminal that a program in between opened for it, whose mode cannot be read from
    /// outside.
    Shell { on_given_terminal: bool },
    /// A program behind which a shell may run where the table cannot show it.
    Relay,
    /// Any other program: a password prompt, an interpreter, a terminal multiplexer, or what
    /// a shell runs in its own job while it starts.
    Other(String),
}

/// Whether the Warpify script may be typed into a terminal now. `says_it_waits` is the sign a
/// line editor gives when it starts reading (bracketed paste turned on); `reads_key_by_key`
/// is the mode a line editor puts its terminal in, known only for a terminal of this machine.
pub fn may_type_script(
    program: Option<&ForegroundProgram>,
    says_it_waits: bool,
    reads_key_by_key: bool,
) -> bool {
    match program {
        Some(ForegroundProgram::Shell {
            on_given_terminal: true,
        }) => says_it_waits || reads_key_by_key,
        // A shell that cannot be seen, or the process table itself could not be read: the sign
        // of the line editor is all there is.
        Some(ForegroundProgram::Shell {
            on_given_terminal: false,
        })
        | Some(ForegroundProgram::Relay)
        | None => says_it_waits,
        Some(ForegroundProgram::Other(_)) => false,
    }
}

impl ProcessTable {
    pub fn parse(output: &str) -> Self {
        let processes = output.lines().filter_map(parse_line).collect();
        Self { processes }
    }

    /// The program that reads what is typed into the terminal whose foreground process
    /// group is `group`; `None` when the table does not hold that group.
    pub fn foreground_program(&self, group: i32) -> Option<ForegroundProgram> {
        let mut children: HashMap<i32, Vec<&Process>> = HashMap::new();
        for process in &self.processes {
            children.entry(process.parent).or_default().push(process);
        }

        let mut group = group;
        let mut on_given_terminal = true;
        for _ in 0..MAX_NESTED_TERMINALS {
            let members: Vec<&Process> = self
                .processes
                .iter()
                .filter(|process| process.group == group)
                .collect();
            let leader = members
                .iter()
                .find(|process| process.pid == group)
                .or(members.first())?;
            let terminal = leader.terminal.as_deref();

            // A descendant in the foreground of another terminal reads the keys in the
            // end: the nearest one is followed.
            let mut seen: HashSet<i32> = members.iter().map(|process| process.pid).collect();
            let mut queue: Vec<&Process> = members.clone();
            let mut inner = None;
            let mut next = 0;
            while next < queue.len() && inner.is_none() {
                let process = queue[next];
                next += 1;
                for child in children.get(&process.pid).into_iter().flatten() {
                    if !seen.insert(child.pid) {
                        continue;
                    }
                    if child.terminal.is_some()
                        && child.terminal.as_deref() != terminal
                        && child.group == child.foreground_group
                    {
                        inner = Some(child.group);
                        break;
                    }
                    queue.push(child);
                }
            }

            match inner {
                Some(inner_group) => {
                    group = inner_group;
                    on_given_terminal = false;
                }
                None => {
                    let name = leader.name.as_str();
                    // What a shell runs in its own job (a startup file's command) may be the
                    // one reading.
                    if let Some(other) = members.iter().find(|process| process.pid != leader.pid)
                        && SHELLS.contains(&name)
                    {
                        return Some(ForegroundProgram::Other(other.name.clone()));
                    }
                    return Some(if SHELLS.contains(&name) {
                        ForegroundProgram::Shell { on_given_terminal }
                    } else if RELAYS.contains(&name) {
                        ForegroundProgram::Relay
                    } else {
                        ForegroundProgram::Other(name.to_owned())
                    });
                }
            }
        }
        None
    }

    /// The foreground process group of the terminal that the process `pid` runs on.
    pub fn foreground_group_of(&self, pid: i32) -> Option<i32> {
        self.processes
            .iter()
            .find(|process| process.pid == pid)
            .map(|process| process.foreground_group)
            .filter(|group| *group > 0)
    }
}

fn parse_line(line: &str) -> Option<Process> {
    let mut fields = line.split_whitespace();
    let pid = fields.next()?.parse().ok()?;
    let parent = fields.next()?.parse().ok()?;
    let group = fields.next()?.parse().ok()?;
    let foreground_group = fields.next()?.parse().ok()?;
    let terminal = fields.next()?;
    let terminal = (!terminal.chars().all(|c| matches!(c, '?' | '-'))).then(|| terminal.to_owned());
    // macOS prints the program's path, which may hold spaces, and a login shell as `-zsh`.
    let program = fields.collect::<Vec<_>>().join(" ");
    let name = program
        .rsplit('/')
        .next()
        .unwrap_or(&program)
        .trim_start_matches('-')
        .to_owned();
    if name.is_empty() {
        return None;
    }
    Some(Process {
        pid,
        parent,
        group,
        foreground_group,
        terminal,
        name,
    })
}

/// The program that reads what is typed into the terminal whose pseudo-terminal is `fd`, on
/// this machine. Runs `ps`: call it off the main thread.
pub fn local_foreground_program(fd: i32) -> Option<ForegroundProgram> {
    // SAFETY: tcgetpgrp only reads the terminal's foreground process group.
    let group = unsafe { libc::tcgetpgrp(fd) };
    if group <= 0 {
        return None;
    }
    let mut arguments = PROCESS_TABLE_COMMAND.split(' ');
    let output = command::blocking::Command::new(arguments.next()?)
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    ProcessTable::parse(&String::from_utf8_lossy(&output.stdout)).foreground_program(group)
}

#[cfg(test)]
#[path = "foreground_shell_tests.rs"]
mod tests;
