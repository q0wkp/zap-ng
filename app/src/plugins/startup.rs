// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Plugins that run before the main window: an import, and the conversion of configuration an
//! earlier version left. Nothing may read the settings or the database until they are done, so
//! the main window waits for them, however long they take.
//!
//! What takes longer than a moment is shown in a small window, which says what runs and stops
//! it. A process can run only one event loop, and this one's belongs to the main window, so the
//! small one is a process of its own, the same executable with a worker subcommand. It is told
//! the state in lines on its standard input and exits when that closes; a click on Stop is a
//! line on its standard output. Closing the window stops the plugin too.

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use command::blocking::Command;
use instant::Instant;
use warp_core::ui::appearance::Appearance;
use warpui::elements::{
    Container, CrossAxisAlignment, Flex, MainAxisAlignment, MainAxisSize, MouseStateHandle,
    ParentElement, Shrinkable,
};
use warpui::platform::{AppBuilder, AppCallbacks, WindowBounds};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{UiComponent, UiComponentStyles};
use warpui::{
    AddWindowOptions, AppContext, Element, Entity, SingletonEntity, TypedActionView, View,
    ViewContext,
};
use zap_ng_plugin::{Run, RunState};

/// How long a plugin runs before the window opens: most are done by then.
const DELAY: Duration = Duration::from_secs(1);

/// How often the state is looked at.
const INTERVAL: Duration = Duration::from_millis(100);

/// How long the window has to close by itself.
const CLOSING_LIMIT: Duration = Duration::from_secs(1);

/// How often the window is opened, should it crash.
const OPENINGS: usize = 2;

const NOT_RESPONDING_LINE: &str = "not-responding";
const RUNNING_LINE: &str = "running";
const STOP_LINE: &str = "stop";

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

/// Makes the call `run` of the plugin `plugin_name` names, and lets the user follow and stop
/// it when it takes longer than a moment.
pub(super) fn follow<T>(
    follow: Follow,
    task: Task,
    plugin_name: &(dyn Fn() -> String + Sync),
    run: &Run,
    call: impl FnOnce() -> T,
) -> T {
    follow_with(run, call, |ended| {
        if ended.recv_timeout(DELAY) != Err(RecvTimeoutError::Timeout) {
            return;
        }
        // The settings are not opened yet, but what they say of the language is worth a look.
        if let Some(locale) = crate::settings::language_in_settings_file() {
            crate::i18n::set_locale(locale);
        }
        let (plugin_name, text) = (plugin_name(), task.text());
        match follow {
            Follow::Window => show(run, &ended, || Window::open(&plugin_name, &text)),
            Follow::Terminal => tell(run, &ended, &format!("{plugin_name}: {text}")),
        }
    })
}

/// Makes `call` while `watch` runs beside it; the channel closes when the call is over.
fn follow_with<T>(
    run: &Run,
    call: impl FnOnce() -> T,
    watch: impl FnOnce(Receiver<()>) + Send,
) -> T {
    let (running, ended) = channel::<()>();
    std::thread::scope(|scope| {
        scope.spawn(move || watch(ended));
        let result = call();
        run.end();
        drop(running);
        result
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
/// the user says so.
fn show(run: &Run, ended: &Receiver<()>, mut open: impl FnMut() -> Result<Window>) {
    let mut openings = 0;
    let mut window: Option<Window> = None;
    loop {
        if window.is_none() && openings < OPENINGS {
            openings += 1;
            match open() {
                Ok(opened) => window = Some(opened),
                Err(error) => log::warn!("Can't show which plugin runs: {error:#}"),
            }
        }
        let state = run.state();
        match &mut window {
            Some(open_window) => {
                open_window.show(state);
                match open_window.answer() {
                    Answer::None => {}
                    Answer::Stop => run.stop(),
                    Answer::Crashed => window = None,
                }
            }
            // Nobody can be asked, and the main window is not to wait for good.
            None if openings == OPENINGS && state == RunState::NotResponding => {
                log::warn!("A plugin does not respond, and no window can ask about it");
                run.stop();
            }
            None => {}
        }
        if ended.recv_timeout(INTERVAL) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}

/// What the user did in the window.
enum Answer {
    None,
    Stop,
    Crashed,
}

/// The small window, seen from the process that runs the plugin. Dropping it closes it.
struct Window {
    process: Child,
    state: Option<ChildStdin>,
    shown: Option<RunState>,
    stop_clicked: Arc<AtomicBool>,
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
        Self::start(command)
    }

    fn start(mut command: Command) -> Result<Self> {
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("can't start it")?;
        let state = process.stdin.take();
        let lines = process
            .stdout
            .take()
            .ok_or_else(|| anyhow!("it has no standard output"))?;
        let stop_clicked = Arc::new(AtomicBool::new(false));
        std::thread::spawn({
            let stop_clicked = stop_clicked.clone();
            move || {
                for line in BufReader::new(lines).lines().map_while(Result::ok) {
                    if line == STOP_LINE {
                        stop_clicked.store(true, Ordering::Relaxed);
                    }
                }
            }
        });
        Ok(Self {
            process,
            state,
            shown: None,
            stop_clicked,
        })
    }

    fn show(&mut self, state: RunState) {
        let line = match state {
            _ if self.shown == Some(state) => return,
            RunState::Running => RUNNING_LINE,
            RunState::NotResponding => NOT_RESPONDING_LINE,
            RunState::Ended => return,
        };
        self.shown = Some(state);
        if let Some(input) = &mut self.state {
            // A window that is gone is noticed by its exit.
            let _ = writeln!(input, "{line}");
        }
    }

    fn answer(&mut self) -> Answer {
        if self.stop_clicked.load(Ordering::Relaxed) {
            return Answer::Stop;
        }
        match self.process.try_wait() {
            // The user closed it.
            Ok(Some(status)) if status.success() => Answer::Stop,
            Ok(Some(status)) => {
                log::warn!("The window that shows which plugin runs ended: {status}");
                Answer::Crashed
            }
            Ok(None) => Answer::None,
            Err(error) => {
                log::warn!("Can't tell whether the window still runs: {error}");
                Answer::None
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        drop(self.state.take());
        let asked = Instant::now();
        while asked.elapsed() < CLOSING_LIMIT {
            if !matches!(self.process.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Runs the small window, as the process of its own that it is, until its standard input closes
/// or the user closes it.
pub fn run_window(name: &str, text: &str, language: Option<&str>) -> Result<()> {
    if let Some(language) = language {
        crate::i18n::set_locale(language);
    }
    let (sender, states) = async_channel::unbounded();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            let _ = sender.try_send(line == NOT_RESPONDING_LINE);
        }
        // Whoever opened the window is done with it, or gone.
        end_window();
    });

    let callbacks = AppCallbacks {
        // On macOS an application outlives its windows.
        on_window_will_close: Some(Box::new(|_, _| end_window())),
        ..Default::default()
    };
    #[allow(unused_mut)]
    let mut app = AppBuilder::new(callbacks, Box::new(crate::ASSETS), None);
    #[cfg(target_os = "macos")]
    {
        use warpui::platform::mac::AppExt as _;
        // The main window's application is the one the Dock shows.
        app.set_show_dock_icon_on_launch(false);
        app.set_activate_on_launch(true);
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        use warpui::platform::linux::{AppBuilderExt as _, is_wayland_env_var_set};
        app.set_window_class(warp_core::channel::ChannelState::app_id().to_string());
        // As the application does while its setting is not changed.
        app.force_x11(!is_wayland_env_var_set());
    }
    let (name, text) = (name.to_owned(), text.to_owned());
    app.run(move |ctx| {
        crate::appearance::register_default_appearance(ctx);
        ctx.add_window(
            AddWindowOptions {
                title: Some(name.clone()),
                window_bounds: WindowBounds::ExactSize(warpui::geometry::vector::vec2f(480., 160.)),
                ..Default::default()
            },
            |ctx| {
                let _ = ctx.spawn_stream_local(
                    states,
                    |view: &mut ProgressView, not_responding, ctx| {
                        view.not_responding = not_responding;
                        ctx.notify();
                    },
                    |_, _| {},
                );
                ProgressView {
                    name,
                    text,
                    not_responding: false,
                    stopping: false,
                    button_state: MouseStateHandle::default(),
                }
            },
        );
    })
}

/// Ends the small window's process. Nothing in it needs cleaning up, and a graphics driver's own
/// clean-up at exit may abort while its threads still draw, which would look like a crash.
fn end_window() -> ! {
    // SAFETY: `_exit` ends the process and touches none of its memory.
    unsafe { libc::_exit(0) }
}

/// What the small window shows: the plugin, what it does or that it does not respond, and Stop.
struct ProgressView {
    name: String,
    text: String,
    not_responding: bool,
    stopping: bool,
    button_state: MouseStateHandle,
}

#[derive(Clone, Debug, PartialEq)]
enum ProgressViewAction {
    Stop,
}

impl Entity for ProgressView {
    type Event = ();
}

impl TypedActionView for ProgressView {
    type Action = ProgressViewAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            ProgressViewAction::Stop => {
                self.stopping = true;
                ctx.notify();
                let mut output = std::io::stdout();
                if writeln!(output, "{STOP_LINE}")
                    .and_then(|()| output.flush())
                    .is_err()
                {
                    end_window();
                }
            }
        }
    }
}

impl View for ProgressView {
    fn ui_name() -> &'static str {
        "PluginProgressView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let ui_builder = appearance.ui_builder();
        let background = theme.background();
        let line = |text: String, color| {
            let line = ui_builder.paragraph(text).with_style(UiComponentStyles {
                font_color: Some(color),
                font_size: Some(13.),
                ..Default::default()
            });
            Container::new(line.build().finish())
                .with_margin_top(6.)
                .finish()
        };
        let secondary = theme.sub_text_color(background).into_solid();
        let mut texts = Flex::column().with_child(
            ui_builder
                .paragraph(self.name.clone())
                .with_style(UiComponentStyles {
                    font_color: Some(theme.main_text_color(background).into_solid()),
                    font_size: Some(15.),
                    ..Default::default()
                })
                .build()
                .finish(),
        );
        if self.not_responding {
            texts.add_child(line(
                crate::t!("plugins-not-responding"),
                theme.ui_warning_color(),
            ));
            texts.add_child(line(crate::t!("plugins-not-responding-note"), secondary));
        } else {
            texts.add_child(line(self.text.clone(), secondary));
        }
        let texts = texts.finish();
        let stop = ui_builder
            .button(ButtonVariant::Secondary, self.button_state.clone())
            .with_text_label(crate::t!("common-stop"));
        let stop = if self.stopping {
            stop.disabled().build().finish()
        } else {
            stop.build()
                .on_click(|ctx, _, _| ctx.dispatch_typed_action(ProgressViewAction::Stop))
                .finish()
        };
        let row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_child(Shrinkable::new(1., texts).finish())
            .with_child(Container::new(stop).with_margin_left(16.).finish())
            .finish();
        let centered = Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::Center)
            .with_child(row)
            .finish();
        Container::new(centered)
            .with_uniform_padding(24.)
            .with_background(background)
            .finish()
    }
}

#[cfg(test)]
#[path = "startup_tests.rs"]
mod tests;
