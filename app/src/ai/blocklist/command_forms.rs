// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The forms in which the command deny list reads a command.
//!
//! One command can be written in many ways, and an entry of the deny list is to stop all of
//! them. So a command is matched as it is written, then without each wrapper in front of it
//! (`sudo -u root env A=1 rm x` is also `env A=1 rm x` and `rm x`), and each of these also in
//! a plain spelling: one space between words, no quotes that change nothing, no comment, and
//! the bare name of a program given by its path. The ask list and the allow list do not use
//! this: they see a command as it is written.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use warp_completer::parsers::simple::decompose_command;
use warp_util::path::EscapeChar;

/// A program or a shell keyword that runs the command after it.
struct Wrapper {
    names: &'static [&'static str],
    /// The short options that take the next word as their value.
    short_with_value: &'static str,
    /// The long options that take the next word as their value.
    long_with_value: &'static [&'static str],
    /// How many words stand between the options and the command.
    operands: usize,
}

const WRAPPERS: &[Wrapper] = &[
    Wrapper {
        names: &["sudo"],
        short_with_value: "CDghpRrTtUu",
        long_with_value: &[
            "--chdir",
            "--chroot",
            "--close-from",
            "--command-timeout",
            "--group",
            "--host",
            "--other-user",
            "--prompt",
            "--role",
            "--type",
            "--user",
        ],
        operands: 0,
    },
    Wrapper {
        names: &["doas"],
        short_with_value: "Cu",
        long_with_value: &[],
        operands: 0,
    },
    Wrapper {
        names: &["pkexec"],
        short_with_value: "",
        long_with_value: &["--user"],
        operands: 0,
    },
    Wrapper {
        names: &["env"],
        short_with_value: "CPu",
        long_with_value: &["--chdir", "--unset"],
        operands: 0,
    },
    Wrapper {
        names: &["time"],
        short_with_value: "fo",
        long_with_value: &["--format", "--output"],
        operands: 0,
    },
    Wrapper {
        names: &["nice"],
        short_with_value: "n",
        long_with_value: &["--adjustment"],
        operands: 0,
    },
    Wrapper {
        names: &["ionice"],
        short_with_value: "cn",
        long_with_value: &["--class", "--classdata"],
        operands: 0,
    },
    Wrapper {
        names: &["stdbuf"],
        short_with_value: "eio",
        long_with_value: &["--error", "--input", "--output"],
        operands: 0,
    },
    Wrapper {
        names: &["timeout", "gtimeout"],
        short_with_value: "ks",
        long_with_value: &["--kill-after", "--signal"],
        operands: 1,
    },
    // The operand is the CPU mask or list.
    Wrapper {
        names: &["taskset"],
        short_with_value: "",
        long_with_value: &[],
        operands: 1,
    },
    // The operand is the priority.
    Wrapper {
        names: &["chrt"],
        short_with_value: "DPT",
        long_with_value: &["--sched-deadline", "--sched-period", "--sched-runtime"],
        operands: 1,
    },
    Wrapper {
        names: &["caffeinate"],
        short_with_value: "tw",
        long_with_value: &[],
        operands: 0,
    },
    Wrapper {
        names: &["exec"],
        short_with_value: "a",
        long_with_value: &[],
        operands: 0,
    },
    Wrapper {
        names: &["busybox", "builtin", "command", "nohup", "setsid"],
        short_with_value: "",
        long_with_value: &[],
        operands: 0,
    },
    // The shell's keywords that a command can follow.
    Wrapper {
        names: &["!", "do", "elif", "else", "if", "then", "until", "while"],
        short_with_value: "",
        long_with_value: &[],
        operands: 0,
    },
];

/// Every command `line` is composed of, each in all its forms, and the shell functions it
/// defines. The entries of the deny list are matched against these.
pub fn commands_in(line: &str, escape_char: EscapeChar) -> Vec<String> {
    let mut commands = decompose_command(line, escape_char).0;
    if let Cow::Owned(plain) = with_plain_variables(line) {
        commands.extend(decompose_command(&plain, escape_char).0);
    }
    let mut all: Vec<String> = commands.iter().flat_map(|command| forms(command)).collect();
    all.extend(function_definitions(line));
    all
}

/// The forms of `command`, a single command taken out of its command line.
fn forms(command: &str) -> Vec<String> {
    let mut forms = Vec::new();
    let mut rest = command.trim();
    loop {
        rest = without_assignments(rest);
        if rest.is_empty() {
            return forms;
        }
        forms.push(rest.to_owned());
        let plain = plain_spelling(rest);
        if plain != rest {
            forms.push(plain);
        }
        match without_wrapper(rest) {
            Some(wrapped) => rest = wrapped,
            None => return forms,
        }
    }
}

/// `line` with `${NAME}` written as `$NAME`, which is the same variable: the command parser
/// ends a command at an unquoted brace.
fn with_plain_variables(line: &str) -> Cow<'_, str> {
    static BRACED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}").expect("a valid regular expression")
    });
    BRACED.replace_all(line, |captures: &Captures| format!("${}", &captures[1]))
}

/// The shell functions `line` defines, each as `name(){body}` without blanks: the command
/// parser gives a function's commands one by one, and a fork bomb is only one as a whole.
fn function_definitions(line: &str) -> Vec<String> {
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"'[^']*'|"(?:\\.|[^"\\])*""#).expect("a valid regular expression")
    });
    static DEFINITION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[^\s;|&(){}<>]+\s*\(\s*\)\s*\{[^{}]*\}").expect("a valid regular expression")
    });
    if !line.contains('{') {
        return Vec::new();
    }
    DEFINITION
        .find_iter(&QUOTED.replace_all(line, "''"))
        .map(|definition| definition.as_str().split_whitespace().collect())
        .collect()
}

/// What the wrapper at the start of `command` runs, and `None` when there is no wrapper or
/// nothing after it.
fn without_wrapper(command: &str) -> Option<&str> {
    let (word, mut rest) = next_word(command)?;
    let name = program_name(word);
    let wrapper = WRAPPERS
        .iter()
        .find(|wrapper| wrapper.names.contains(&name.as_str()))?;
    while let Some((word, after)) = next_word(rest) {
        let option = unquoted(word);
        if !option.starts_with('-') {
            break;
        }
        rest = after;
        if option == "--" {
            break;
        }
        // `command -v` and `command -V` print what a name stands for and run nothing.
        if name == "command" && option.contains(['v', 'V']) {
            return None;
        }
        if wrapper.takes_next_word(&option) {
            rest = next_word(rest).map_or("", |(_, after)| after);
        }
    }
    for _ in 0..wrapper.operands {
        rest = next_word(rest)?.1;
    }
    let rest = rest.trim_start();
    (!rest.is_empty()).then_some(rest)
}

impl Wrapper {
    /// Whether the word after `option` is its value. In a group of short options (`-Eu root`)
    /// only the last can take it: one before it has the rest of the group as its value.
    fn takes_next_word(&self, option: &str) -> bool {
        if option.starts_with("--") {
            return self.long_with_value.contains(&option);
        }
        let short = &option[1..];
        short
            .find(|letter| self.short_with_value.contains(letter))
            .is_some_and(|position| position + 1 == short.len())
    }
}

/// `command` without the `NAME=value` words at its start.
fn without_assignments(command: &str) -> &str {
    static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*\+?=").expect("a valid regular expression")
    });
    let mut rest = command.trim_start();
    while let Some((word, after)) = next_word(rest) {
        if !ASSIGNMENT.is_match(word) {
            break;
        }
        rest = after.trim_start();
    }
    rest
}

/// `command` with one space between its words, without the quotes that change nothing and
/// without a comment, its program by its bare name. It is one line, since a `.` in an entry does
/// not match a line break.
fn plain_spelling(command: &str) -> String {
    let mut words = Vec::new();
    let mut rest = command;
    while let Some((word, after)) = next_word(rest) {
        if word.starts_with('#') {
            break;
        }
        words.push(if words.is_empty() {
            program_name(word)
        } else {
            without_idle_quotes(word)
        });
        rest = after;
    }
    words.join(" ").replace(['\n', '\r'], " ")
}

/// The name of the program `word` runs: `\rm` and `/usr/bin/rm` are `rm`. A path outside the
/// system's program directories stays, since what is there can be anything.
fn program_name(word: &str) -> String {
    let word = unquoted(word);
    match word.rsplit_once('/') {
        Some((directory, name))
            if directory.starts_with('/') && directory.ends_with("bin") && !name.is_empty() =>
        {
            name.to_owned()
        }
        _ => word,
    }
}

fn unquoted(word: &str) -> String {
    word.replace(['"', '\'', '\\'], "")
}

/// `word` without the quotes around text that means the same without them: `"$HOME"/x` is
/// `$HOME/x`, while `'$HOME'`, `"~"` and `"a b"` stay.
fn without_idle_quotes(word: &str) -> String {
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"'([^'$\s~*?\[\\#`]*)'|"([^"\s~*?\[\\#`]*)""#)
            .expect("a valid regular expression")
    });
    QUOTED
        .replace_all(word, |captures: &Captures| {
            captures
                .get(1)
                .or_else(|| captures.get(2))
                .map_or(String::new(), |text| text.as_str().to_owned())
        })
        .into_owned()
}

/// The first word of `text` and what follows it. Blanks inside quotes, `$(...)` and after a
/// backslash do not end a word.
fn next_word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    if text.is_empty() {
        return None;
    }
    let mut quote = None;
    let mut depth = 0usize;
    let mut chars = text.char_indices();
    while let Some((position, c)) = chars.next() {
        match (quote, c) {
            (Some('\''), '\'') | (Some('"'), '"') => quote = None,
            (Some('\''), _) => {}
            (_, '\\') => {
                chars.next();
            }
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, c) if c.is_whitespace() && depth == 0 => {
                return Some((&text[..position], &text[position..]));
            }
            (None, _) => {}
        }
    }
    Some((text, ""))
}

#[cfg(test)]
#[path = "command_forms_tests.rs"]
mod tests;
