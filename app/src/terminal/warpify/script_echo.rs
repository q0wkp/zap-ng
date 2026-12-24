// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Finding what the shells echoed of the scripts that warpified them, on a screen that holds
//! more than that.

use std::ops::Range;

/// How `init_subshell_command` starts the line it makes, and how that line ends. Here and
/// below all blanks are left out, since the shells break their lines at any of them.
const FIRST_LINES: [(&str, &str); 2] = [
    (
        r#"if[-z"$WARP_BOOTSTRAPPED"];theneval'exportWARP_HONOR_PS1="#,
        "warp_bootstrapped';fi",
    ),
    (
        r#"iftest-z"$WARP_BOOTSTRAPPED";eval'exportWARP_HONOR_PS1="#,
        "warp_bootstrapped';end",
    ),
];
/// The line that begins the body of the script for bash and zsh, which ends with a line `EOM`.
const BODY_START: &str = "WARP_BOOTSTRAP_VAR<<'EOM'";
const BODY_END: &str = "EOM";
/// What bash is sent after the body, within a few rows.
const BODY_EVAL: &str = r#"eval"$WARP_BOOTSTRAP_VAR";unsetWARP_BOOTSTRAP_VAR"#;
const ROWS_TO_BODY_EVAL: usize = 5;
/// The end of the script for fish, which redraws the whole of it more than once.
const FISH_BODY_END: &str = "fish_private_mode$saved_fish_private_mode";
/// How a fish on this computer is told to read the script from a temporary file.
const FISH_SOURCE: &str = "source'/";
const FISH_SOURCE_FILE: &str = "/.tmp";

/// The rows to take off a screen a zmx session drew, given the text of each: the blank ones it
/// starts with, and every script that warpified the shell there, with its prompt and the blank
/// rows above it, which zmx leaves where it clears the screen. A script whose end is not found
/// stays whole, so that nothing else is taken for a part of it.
pub fn rows_to_remove<'a>(rows: impl IntoIterator<Item = &'a str>) -> Vec<Range<usize>> {
    let screen = Screen::new(rows);
    let mut scripts: Vec<(usize, &str)> = FIRST_LINES
        .iter()
        .flat_map(|(start, end)| {
            let found = screen.text.match_indices(start);
            found.map(|(offset, _)| (offset, *end))
        })
        .collect();
    scripts.sort_unstable();

    let mut removed: Vec<Range<usize>> = Vec::new();
    let blank = (0..screen.starts.len())
        .take_while(|row| screen.row(*row).is_empty())
        .count();
    if blank > 0 {
        removed.push(0..blank);
    }
    for (index, (offset, line_end)) in scripts.iter().enumerate() {
        let limit = scripts
            .get(index + 1)
            .map_or(screen.text.len(), |next| next.0);
        let Some(end) = screen.end_of(line_end, *offset..limit) else {
            continue;
        };
        let end = screen.end_of_body(end..limit).unwrap_or(end);
        let above = removed.last().map_or(0, |before| before.end);
        let start = (above..screen.row_at(*offset))
            .rfind(|row| !screen.row(*row).is_empty())
            .map_or(above, |row| row + 1);
        let rows = start..screen.row_at(end - 1) + 1;
        match removed.last_mut() {
            // Two scripts in a row, or one after the blank rows at the top.
            Some(before) if before.end >= rows.start => before.end = rows.end,
            _ => removed.push(rows),
        }
    }
    removed
}

/// What rows show, one after the other and without their blanks.
struct Screen {
    text: String,
    /// Where in `text` each row starts.
    starts: Vec<usize>,
}

impl Screen {
    fn new<'a>(rows: impl IntoIterator<Item = &'a str>) -> Self {
        let mut text = String::new();
        let mut starts = Vec::new();
        for row in rows {
            starts.push(text.len());
            text.extend(row.chars().filter(|c| !c.is_whitespace()));
        }
        Self { text, starts }
    }

    fn row(&self, row: usize) -> &str {
        let end = self.starts.get(row + 1).copied();
        &self.text[self.starts[row]..end.unwrap_or(self.text.len())]
    }

    /// The row that shows what is at `offset`.
    fn row_at(&self, offset: usize) -> usize {
        self.starts.partition_point(|start| *start <= offset) - 1
    }

    /// Where the first `words` in `range` end.
    fn end_of(&self, words: &str, range: Range<usize>) -> Option<usize> {
        let found = self.text[range.clone()].find(words)?;
        Some(range.start + found + words.len())
    }

    /// Where the body of the script ends that a shell warpified for the first time is sent
    /// after the first line, if `range`, which starts at the end of that line, holds it.
    fn end_of_body(&self, range: Range<usize>) -> Option<usize> {
        if let Some(start) = self.end_of(BODY_START, range.clone()) {
            // Behind a prompt for further lines, in bash.
            let last = (self.row_at(start - 1) + 1..self.starts.len())
                .take_while(|row| self.starts[*row] < range.end)
                .find(|row| self.row(*row).ends_with(BODY_END))?;
            let end = self.starts[last] + self.row(last).len();
            let eval = self
                .end_of(BODY_EVAL, end..range.end)
                .filter(|eval| self.row_at(eval - 1) <= last + ROWS_TO_BODY_EVAL);
            return Some(eval.unwrap_or(end));
        }
        if let Some(last) = self.text[range.clone()].rfind(FISH_BODY_END) {
            let last = self.row_at(range.start + last);
            let closed = self.starts.len() > last + 1 && self.row(last + 1) == "end";
            let last = last + usize::from(closed);
            return Some(self.starts[last] + self.row(last).len());
        }
        let row = self.row_at(range.start - 1) + 1;
        let is_source = row < self.starts.len()
            && self.starts[row] < range.end
            && self.row(row).contains(FISH_SOURCE)
            && self.row(row).contains(FISH_SOURCE_FILE);
        is_source.then(|| self.starts[row] + self.row(row).len())
    }
}

#[cfg(test)]
#[path = "script_echo_tests.rs"]
mod tests;
