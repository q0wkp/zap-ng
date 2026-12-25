// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Plugins that run before the main window: an import, and the conversion of configuration an
//! earlier version left. Nothing may read the settings or the database until they are done, so
//! the main window waits for them, however long they take.
//!
//! What takes longer than a moment is shown in a small window, which says what runs and how far
//! it is, and stops it. A process can run only one event loop, and this one's belongs to the main
//! window, so the small one is a process of its own, the same executable with a worker
//! subcommand. It is told the state and the progress in lines on its standard input and exits
//! when that closes; its first frame and a click on Stop are lines on its standard output.
//! Closing the window stops the plugin too. What it shows is in [`super::startup_window`].
//!
//! While the user can see the window, only the user stops a plugin. Where no window could be
//! shown, one that does not respond is stopped by itself, so that ZapNG opens; the user is told
//! then ([`super::failure`]).

use std::collections::VecDeque;
use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::process::{Child, ChildStderr, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use command::blocking::Command;
use instant::Instant;
use zap_ng_plugin::{Plugin, Progress, Run, RunState};

use super::failure;

/// How long a plugin runs before the window opens: most are done by then.
const DELAY: Duration = Duration::from_secs(1);

/// How often the state is looked at.
const INTERVAL: Duration = Duration::from_millis(100);

/// How long the window has to close by itself.
const CLOSING_LIMIT: Duration = Duration::from_secs(1);

/// How long the window has to draw its first frame. It takes about a second; a slow computer
/// that is still starting other programs may need several.
const DRAWING_LIMIT: Duration = Duration::from_secs(20);

/// How often the window is opened, should it fail.
const OPENINGS: usize = 2;

/// How much is kept of what the window writes to its standard error, in bytes.
const KEPT_OUTPUT: usize = 4 * 1024;

/// How long what a window that ended wrote to its standard error is waited for: a process it
/// started may still hold it open.
const OUTPUT_LIMIT: Duration = Duration::from_millis(500);

const RUNNING_LINE: &str = "running";
const NOT_RESPONDING_LINE: &str = "not-responding";
/// Followed by the figure and the step, each after a space.
const PROGRESS_LINE: &str = "progress";
/// Stands for the figure while there is none.
const NO_FIGURE: &str = "-";

pub(super) const DRAWN_LINE: &str = "drawn";
pub(super) const STOP_LINE: &str = "stop";

/// What the small window is told.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum News {
    Running,
    NotResponding,
    Progress(Progress),
}

impl News {
    fn line(&self) -> String {
        match self {
            News::Running => RUNNING_LINE.to_owned(),
            News::NotResponding => NOT_RESPONDING_LINE.to_owned(),
            News::Progress(Progress { fraction, step }) => {
                let figure = fraction.map_or(NO_FIGURE.to_owned(), |figure| figure.to_string());
                let step = step.replace(char::is_control, " ");
                format!("{PROGRESS_LINE} {figure} {step}")
            }
        }
    }

    pub(super) fn of_line(line: &str) -> Option<Self> {
        let mut words = line.splitn(3, ' ');
        match words.next()? {
            RUNNING_LINE => Some(News::Running),
            NOT_RESPONDING_LINE => Some(News::NotResponding),
            PROGRESS_LINE => Some(News::Progress(Progress {
                fraction: words.next()?.parse().ok(),
                step: words.next().unwrap_or_default().to_owned(),
            })),
            _ => None,
        }
    }
}

/// What a plugin does before the main window opens.
#[derive(Clone, Copy, Debug)]
pub(super) enum Task {
    Import,
    Migration,
}

impl Task {
    fn text(self) -> String {
        match self {
            Task::Import => crate::t!("plugins-startup-import"),
            Task::Migration => crate::t!("plugins-startup-migration"),
        }
    }
}

/// How the user follows what runs before the main window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// In a small window, as the application does.
    Window,
    /// In lines on standard error, as a command does; Ctrl+C stops it.
    Terminal,
}

/// Makes `call`, which calls `plugin` for `hook` as `run`, and lets the user follow and stop it
/// when it takes longer than a moment. A failure of the plugin that ZapNG's window is to tell of
/// is noted.
pub(super) fn follow<T>(
    follow: Follow,
    task: Task,
    plugin: &Plugin,
    hook: &str,
    run: &Run,
    call: impl FnOnce() -> T,
) -> T {
    let (result, watched) = follow_with(run, call, |ended| {
        if ended.recv_timeout(DELAY) != Err(RecvTimeoutError::Timeout) {
            return Watched::default();
        }
        // The settings are not opened yet, but what they say of the language is worth a look.
        if let Some(locale) = crate::settings::language_in_settings_file() {
            crate::i18n::set_locale(locale);
        }
        let (plugin_name, text) = (super::shown_name(plugin), task.text());
        match follow {
            Follow::Window => {
                let languages = super::languages();
                let step_text = |step: &str| match plugin.manifest.steps.get(step) {
                    Some(text) => text.get(&languages).to_owned(),
                    None => step.to_owned(),
                };
                show(run, &ended, &step_text, || {
                    Window::open(&plugin_name, &text)
                })
            }
            Follow::Terminal => {
                tell(run, &ended, &format!("{plugin_name}: {text}"));
                Watched::default()
            }
        }
    });
    if follow == Follow::Window {
        failure::note(plugin, hook, run, watched);
    }
    result
}

/// What came of showing a call to the user.
#[derive(Default)]
pub(super) struct Watched {
    /// Why each window that could not be shown, or went away by itself, did.
    pub failed_windows: Vec<String>,
    /// Set when the call was stopped because no window could be shown and the plugin did not
    /// respond.
    pub given_up: Option<GivenUp>,
}

#[derive(Clone, Copy)]
pub(super) struct GivenUp {
    /// How long the call had been going.
    pub after: Duration,
    pub silent_for: Duration,
}

/// Makes `call` while `watch` runs beside it; the channel closes when the call is over.
fn follow_with<T, W: Send>(
    run: &Run,
    call: impl FnOnce() -> T,
    watch: impl FnOnce(Receiver<()>) -> W + Send,
) -> (T, W) {
    let (running, ended) = channel::<()>();
    std::thread::scope(|scope| {
        let watching = scope.spawn(move || watch(ended));
        let result = call();
        run.end();
        drop(running);
        let watched = watching
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        (result, watched)
    })
}

/// Writes what runs, and each change of its state, to standard error.
fn tell(run: &Run, ended: &Receiver<()>, what: &str) {
    eprintln!("{what}");
    let mut told = RunState::Running;
    while ended.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout) {
        let state = run.state();
        if state == RunState::NotResponding && told != state {
            eprintln!("{}", crate::t!("plugins-startup-not-responding-terminal"));
        }
        told = state;
    }
}

/// Shows the state of `run` in the window `open` opens until the call is over, and stops it when
/// the user says so. `step_text` gives the text of a step's name.
fn show(
    run: &Run,
    ended: &Receiver<()>,
    step_text: &dyn Fn(&str) -> String,
    mut open: impl FnMut() -> Result<Window>,
) -> Watched {
    let mut watched = Watched::default();
    let mut openings = 0;
    let mut window: Option<Window> = None;
    loop {
        if window.is_none() && openings < OPENINGS {
            openings += 1;
            match open() {
                Ok(opened) => window = Some(opened),
                Err(error) => watched.window_failed(format!("{error:#}")),
            }
        }
        let state = run.state();
        match &mut window {
            Some(open_window) => {
                open_window.show_state(state);
                if let Some(Progress { fraction, step }) = run.progress() {
                    let step = step_text(&step);
                    open_window.show_progress(Progress { fraction, step });
                }
                match open_window.answer() {
                    Answer::None => {}
                    Answer::Stop => run.stop(),
                    Answer::Failed(reason) => {
                        window = None;
                        watched.window_failed(reason);
                    }
                }
            }
            // Nobody can be asked, and the main window is not to wait for good.
            None if openings == OPENINGS
                && state == RunState::NotResponding
                && !run.is_stop_requested() =>
            {
                let silent_for = run.silent_for();
                watched.given_up = Some(GivenUp {
                    after: run.elapsed(),
                    silent_for,
                });
                run.stop();
            }
            None => {}
        }
        if ended.recv_timeout(INTERVAL) != Err(RecvTimeoutError::Timeout) {
            return watched;
        }
    }
}

impl Watched {
    fn window_failed(&mut self, reason: String) {
        log::warn!("The window that shows which plugin runs failed: {reason}");
        self.failed_windows.push(reason);
    }
}

/// What the user did in the window, or the window by itself.
enum Answer {
    None,
    Stop,
    Failed(String),
}

/// The small window, seen from the process that runs the plugin. Dropping it closes it.
struct Window {
    process: Child,
    input: Option<ChildStdin>,
    shown_state: Option<News>,
    shown_progress: Option<News>,
    opened_at: Instant,
    /// The time it has for its first frame.
    drawing_limit: Duration,
    drawn: Arc<AtomicBool>,
    stop_clicked: Arc<AtomicBool>,
    output: Output,
}

impl Window {
    fn open(plugin_name: &str, text: &str) -> Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command
            .arg("plugin-progress")
            .args(["--name", plugin_name])
            .args(["--text", text]);
        if let Some(language) = crate::i18n::current_languages().first() {
            command.arg("--language").arg(language.to_string());
        }
        Self::start(command, DRAWING_LIMIT)
    }

    fn start(mut command: Command, drawing_limit: Duration) -> Result<Self> {
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("can't start it")?;
        let input = process.stdin.take();
        let lines = process
            .stdout
            .take()
            .ok_or_else(|| anyhow!("it has no standard output"))?;
        let output = Output::of(process.stderr.take());
        let drawn = Arc::new(AtomicBool::new(false));
        let stop_clicked = Arc::new(AtomicBool::new(false));
        std::thread::spawn({
            let (drawn, stop_clicked) = (drawn.clone(), stop_clicked.clone());
            move || {
                for line in BufReader::new(lines).lines().map_while(Result::ok) {
                    match line.as_str() {
                        DRAWN_LINE => drawn.store(true, Ordering::Relaxed),
                        STOP_LINE => stop_clicked.store(true, Ordering::Relaxed),
                        _ => {}
                    }
                }
            }
        });
        Ok(Self {
            process,
            input,
            shown_state: None,
            shown_progress: None,
            opened_at: Instant::now(),
            drawing_limit,
            drawn,
            stop_clicked,
            output,
        })
    }

    fn show_state(&mut self, state: RunState) {
        let news = match state {
            RunState::Running => News::Running,
            RunState::NotResponding => News::NotResponding,
            RunState::Ended => return,
        };
        if self.shown_state.as_ref() != Some(&news) {
            self.tell(&news);
            self.shown_state = Some(news);
        }
    }

    fn show_progress(&mut self, progress: Progress) {
        let news = News::Progress(progress);
        if self.shown_progress.as_ref() != Some(&news) {
            self.tell(&news);
            self.shown_progress = Some(news);
        }
    }

    fn tell(&mut self, news: &News) {
        if let Some(input) = &mut self.input {
            // A window that is gone is noticed by its exit.
            let _ = writeln!(input, "{}", news.line());
        }
    }

    fn answer(&mut self) -> Answer {
        if self.stop_clicked.load(Ordering::Relaxed) {
            return Answer::Stop;
        }
        match self.process.try_wait() {
            // The user closed it.
            Ok(Some(status)) if status.success() => Answer::Stop,
            Ok(Some(status)) => Answer::Failed(format!("{status}{}", self.output.last())),
            Ok(None)
                if !self.drawn.load(Ordering::Relaxed)
                    && self.opened_at.elapsed() >= self.drawing_limit =>
            {
                self.end();
                Answer::Failed(format!(
                    "it drew nothing within {} s{}",
                    self.drawing_limit.as_secs(),
                    self.output.last()
                ))
            }
            Ok(None) => Answer::None,
            Err(error) => {
                log::warn!("Can't tell whether the window still runs: {error}");
                Answer::None
            }
        }
    }

    /// Ends its process at once.
    fn end(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        drop(self.input.take());
        let asked = Instant::now();
        while asked.elapsed() < CLOSING_LIMIT {
            if !matches!(self.process.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.end();
    }
}

/// What the window writes to its standard error, which goes on to this process's own.
struct Output {
    last: Arc<Mutex<VecDeque<u8>>>,
    ended: Receiver<()>,
}

impl Output {
    fn of(stream: Option<ChildStderr>) -> Self {
        let last = Arc::<Mutex<VecDeque<u8>>>::default();
        let (reading, ended) = channel();
        if let Some(mut stream) = stream {
            let last = last.clone();
            std::thread::spawn(move || {
                let _reading = reading;
                let mut piece = [0; 1024];
                while let Ok(length @ 1..) = stream.read(&mut piece) {
                    let _ = std::io::stderr().write_all(&piece[..length]);
                    let mut last = last.lock().unwrap_or_else(PoisonError::into_inner);
                    last.extend(&piece[..length]);
                    let excess = last.len().saturating_sub(KEPT_OUTPUT);
                    last.drain(..excess);
                }
            });
        }
        Self { last, ended }
    }

    /// What it wrote last, on lines of its own; nothing if it wrote nothing.
    fn last(&self) -> String {
        let _ = self.ended.recv_timeout(OUTPUT_LIMIT);
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let text: Vec<u8> = last.iter().copied().collect();
        String::from_utf8_lossy(&text)
            .trim()
            .lines()
            .flat_map(|line| ["\n    ", line])
            .collect()
    }
}

#[cfg(test)]
#[path = "startup_tests.rs"]
mod tests;
