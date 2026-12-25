// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! The small window that shows a plugin running before the main window opens, from the inside:
//! the process [`super::startup`] starts.
//!
//! It is drawn like ZapNG's own dialogs, in the look the settings files ask for at that moment.

use std::io::Write as _;
use std::time::Duration;

use anyhow::Result;
use instant::Instant;
use pathfinder_color::ColorU;
use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::{Vector2F, vec2f};
use warp_core::ui::appearance::{Appearance, DEFAULT_UI_FONT_SIZE};
use warp_core::ui::theme::color::internal_colors;
use warpui::r#async::Timer;
use warpui::elements::{
    Border, Container, CornerRadius, CrossAxisAlignment, Flex, MainAxisAlignment, MainAxisSize,
    MouseStateHandle, ParentElement, Point, Radius,
};
use warpui::event::DispatchedEvent;
use warpui::fonts::Weight;
use warpui::platform::{AppBuilder, AppCallbacks, Cursor, WindowBounds};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{UiComponent, UiComponentStyles};
use warpui::{
    AddWindowOptions, AfterLayoutContext, AppContext, DisplayIdx, Element, Entity, EventContext,
    LayoutContext, PaintContext, SingletonEntity, SizeConstraint, TypedActionView, View,
    ViewContext, WindowId,
};
use zap_ng_plugin::Progress;

use super::startup::{DRAWN_LINE, News, STOP_LINE};
use crate::ssh_profiles::toolbar_reveal::{FRAME, Slide, standard_curve};
use crate::ui_components::dialog::dialog_styles;

/// The window's size at the default font size.
const SIZE: (f32, f32) = (480., 192.);
const PADDING: f32 = 24.;
/// The button's, at the same font size.
const BUTTON_SIZE: (f32, f32) = (96., 36.);
/// What macOS draws its own window buttons on.
const TITLE_BAR_HEIGHT: f32 = if cfg!(target_os = "macos") { 28. } else { 0. };

/// While this is set, the window's process starts and draws nothing, as where no window can be
/// shown.
#[cfg(feature = "integration_tests")]
pub const NO_WINDOW_ENV_VAR: &str = "WARP_TEST_PLUGIN_PROGRESS_NO_WINDOW";

/// Runs the small window, as the process of its own that it is, until its standard input closes
/// or the user closes it.
pub fn run_window(name: &str, text: &str, language: Option<&str>) -> Result<()> {
    if let Some(language) = language {
        crate::i18n::set_locale(language);
    }
    let (sender, news) = async_channel::unbounded();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if let Some(news) = News::of_line(&line) {
                let _ = sender.try_send(news);
            }
        }
        // Whoever opened the window is done with it, or gone.
        end_window();
    });
    #[cfg(feature = "integration_tests")]
    if std::env::var_os(NO_WINDOW_ENV_VAR).is_some() {
        loop {
            std::thread::park();
        }
    }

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
        crate::appearance::register_appearance_in_files(ctx);
        let size = window_size(Appearance::as_ref(ctx).ui_font_size());
        ctx.add_window(
            AddWindowOptions {
                title: Some(name.clone()),
                window_bounds: in_the_middle(size, ctx),
                ..Default::default()
            },
            |ctx| {
                let _ = ctx.spawn_stream_local(news, ProgressView::hear, |_, _| {});
                ctx.on_next_frame_drawn(|| say(DRAWN_LINE));
                ProgressView::new(name, text, ctx.window_id())
            },
        );
    })
}

/// Tells the application something. Without anyone to tell, nobody waits for the window either.
fn say(line: &str) {
    let mut output = std::io::stdout();
    if writeln!(output, "{line}")
        .and_then(|()| output.flush())
        .is_err()
    {
        end_window();
    }
}

/// Ends the small window's process. Nothing in it needs cleaning up, and a graphics driver's own
/// clean-up at exit may abort while its threads still draw, which would look like a crash.
fn end_window() -> ! {
    // SAFETY: `_exit` ends the process and touches none of its memory.
    unsafe { libc::_exit(0) }
}

/// Large enough for the text at this size.
fn window_size(font_size: f32) -> Vector2F {
    vec2f(SIZE.0, SIZE.1) * scale(font_size) + vec2f(0., TITLE_BAR_HEIGHT)
}

fn scale(font_size: f32) -> f32 {
    (font_size / DEFAULT_UI_FONT_SIZE).max(1.)
}

/// The middle of the screen in use. macOS opens an application's first window there by itself, and
/// Wayland lets no application choose.
fn in_the_middle(size: Vector2F, ctx: &AppContext) -> WindowBounds {
    if cfg!(target_os = "macos") {
        WindowBounds::ExactSize(size)
    } else {
        let windows = ctx.windows();
        let screens: Vec<_> = std::iter::once(DisplayIdx::Primary)
            .chain((1..windows.display_count()).map(|index| DisplayIdx::External(index - 1)))
            .filter_map(|index| windows.bounds_for_display_idx(index))
            .collect();
        let screen = screen_in_use(windows.active_display_bounds(), &screens);
        WindowBounds::ExactPosition(centered(screen, size))
    }
}

/// `active`, if it is a screen: without a window that has the focus, as when ZapNG is started from
/// an empty desktop, it is a size of no screen, and the first one is taken.
fn screen_in_use(active: RectF, screens: &[RectF]) -> RectF {
    match screens.first() {
        Some(first) if !screens.contains(&active) => *first,
        _ => active,
    }
}

fn centered(screen: RectF, size: Vector2F) -> RectF {
    RectF::new(screen.origin() + (screen.size() - size) * 0.5, size)
}

/// What the small window shows: the plugin, what it does and how far it is or that it does not
/// respond, and Stop.
struct ProgressView {
    window: WindowId,
    name: String,
    /// What the plugin does: its task, until it says which step it is at.
    text: ChangingText,
    bar: Bar,
    /// On its way from running (0) to not responding (1), or back.
    not_responding: Slide,
    /// Whether the view is drawn anew for each frame of that.
    animates: bool,
    stopping: bool,
    button_state: MouseStateHandle,
}

#[derive(Clone, Debug, PartialEq)]
enum ProgressViewAction {
    Stop,
}

impl ProgressView {
    fn new(name: String, text: String, window: WindowId) -> Self {
        Self {
            window,
            name,
            text: ChangingText::new(text),
            bar: Bar::new(Instant::now()),
            not_responding: Slide::default(),
            animates: false,
            stopping: false,
            button_state: MouseStateHandle::default(),
        }
    }

    fn hear(&mut self, news: News, ctx: &mut ViewContext<Self>) {
        let now = Instant::now();
        match news {
            News::Running => self.not_responding.set_shown(false, true, now),
            News::NotResponding => self.not_responding.set_shown(true, true, now),
            News::Progress(Progress { fraction, step }) => {
                if !step.is_empty() {
                    self.text.change(step, now);
                }
                if let Some(fraction) = fraction {
                    self.bar.fill(fraction, now);
                }
            }
        }
        ctx.notify();
        if !self.animates {
            self.animates = true;
            Self::draw_next_frame(ctx);
        }
    }

    fn draw_next_frame(ctx: &mut ViewContext<Self>) {
        let _ = ctx.spawn(async { Timer::after(FRAME).await }, |view, _, ctx| {
            let now = Instant::now();
            view.animates = view.not_responding.is_moving(now) || view.text.is_changing(now);
            ctx.notify();
            if view.animates {
                Self::draw_next_frame(ctx);
            }
        });
    }
}

/// How visible what a running plugin shows and what one that does not respond shows are, on the
/// way from the first (0) to the second (1): one goes before the other comes in its place.
fn visibilities(position: f32) -> (f32, f32) {
    (
        (1. - 2. * position).clamp(0., 1.),
        (2. * position - 1.).clamp(0., 1.),
    )
}

fn faded(color: ColorU, visibility: f32) -> ColorU {
    ColorU {
        a: (f32::from(color.a) * visibility).round() as u8,
        ..color
    }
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
                say(STOP_LINE);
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
        let surface = theme.surface_1();
        let dialog = dialog_styles(appearance);
        let now = Instant::now();
        let (running, not_responding) = visibilities(self.not_responding.position(now));

        let title = ui_builder
            .paragraph(self.name.clone())
            .with_style(UiComponentStyles {
                font_family_id: dialog.font_family_id,
                font_size: Some(appearance.ui_font_heading_3()),
                font_color: dialog.font_color,
                font_weight: dialog.font_weight,
                ..Default::default()
            })
            .build()
            .finish();
        let line = |text: String, color| {
            ui_builder
                .paragraph(text)
                .with_style(UiComponentStyles {
                    font_color: Some(color),
                    font_size: Some(appearance.ui_font_subheading()),
                    ..Default::default()
                })
                .build()
                .finish()
        };
        let secondary = internal_colors::text_sub(theme, surface);
        let (state, below) = if not_responding > 0. {
            (
                line(
                    crate::t!("plugins-not-responding"),
                    faded(theme.ui_warning_color(), not_responding),
                ),
                line(
                    crate::t!("plugins-not-responding-note"),
                    faded(secondary, not_responding),
                ),
            )
        } else {
            let (text, visibility) = self.text.shown(now);
            (
                line(text.to_owned(), faded(secondary, running * visibility)),
                Container::new(
                    ProgressTrack {
                        progress: self.bar,
                        bar: faded(theme.accent().into_solid(), running),
                        track: faded(theme.surface_3().into_solid(), running),
                        size: None,
                        origin: None,
                    }
                    .finish(),
                )
                .with_margin_top(10.)
                .finish(),
            )
        };
        let texts = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(title)
            .with_child(Container::new(state).with_margin_top(8.).finish())
            .with_child(Container::new(below).with_margin_top(4.).finish())
            .finish();

        let stop = ui_builder
            .button(ButtonVariant::Basic, self.button_state.clone())
            .with_centered_text_label(crate::t!("common-stop"))
            .with_style(UiComponentStyles {
                font_size: Some(appearance.ui_font_subheading()),
                font_weight: Some(Weight::Bold),
                width: Some(BUTTON_SIZE.0 * scale(appearance.ui_font_size())),
                height: Some(BUTTON_SIZE.1 * scale(appearance.ui_font_size())),
                ..Default::default()
            });
        let stop = if self.stopping {
            stop.disabled().build().finish()
        } else {
            stop.build()
                .with_cursor(Cursor::PointingHand)
                .on_click(|ctx, _, _| ctx.dispatch_typed_action(ProgressViewAction::Stop))
                .finish()
        };
        let buttons = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::End)
            .with_child(stop)
            .finish();

        let content = Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(texts)
            .with_child(buttons)
            .finish();
        let window = Container::new(content)
            .with_uniform_padding(PADDING)
            .with_padding_top(PADDING + TITLE_BAR_HEIGHT)
            .with_background(surface);
        // Without transparency what is outside a round corner is black.
        let is_transparent = app
            .windows()
            .platform_window(self.window)
            .is_some_and(|window| window.supports_transparency());
        let window = if is_transparent {
            window.with_corner_radius(app.windows().window_corner_radius())
        } else {
            window
        };
        // macOS draws the border of a window itself.
        let window = match dialog.border_color {
            Some(color) if cfg!(not(target_os = "macos")) => {
                window.with_border(Border::all(1.).with_border_fill(color))
            }
            _ => window,
        };
        window.finish()
    }
}

/// A line whose text goes before the next one comes in its place.
struct ChangingText {
    old: String,
    new: String,
    /// When `old` began to go.
    changed_at: Option<Instant>,
}

impl ChangingText {
    const CHANGE: Duration = Duration::from_millis(250);

    fn new(text: String) -> Self {
        Self {
            old: String::new(),
            new: text,
            changed_at: None,
        }
    }

    /// How far the change is, from 0 to 1.
    fn position(&self, now: Instant) -> f32 {
        self.changed_at.map_or(1., |changed_at| {
            let elapsed = now.saturating_duration_since(changed_at);
            (elapsed.as_secs_f32() / Self::CHANGE.as_secs_f32()).min(1.)
        })
    }

    fn is_changing(&self, now: Instant) -> bool {
        self.position(now) < 1.
    }

    fn change(&mut self, text: String, now: Instant) {
        if text == self.new {
            return;
        }
        let position = self.position(now);
        if position > 0.5 {
            // The new one goes from where it has come to.
            self.old = std::mem::take(&mut self.new);
            self.changed_at = Some(now - Self::CHANGE.mul_f32(1. - position));
        }
        self.new = text;
    }

    /// The text there is now, and how visible it is.
    fn shown(&self, now: Instant) -> (&str, f32) {
        let position = self.position(now);
        let (old, new) = visibilities(position);
        if position <= 0.5 {
            (&self.old, old)
        } else {
            (&self.new, new)
        }
    }
}

/// How much of the track is filled. Until there is a figure, a bar runs along the track.
#[derive(Clone, Copy)]
struct Bar {
    opened_at: Instant,
    /// From no figure (0) to the first one (1).
    has_figure: Slide,
    from: f32,
    to: f32,
    changed_at: Instant,
}

impl Bar {
    const CHANGE: Duration = Duration::from_millis(400);
    /// How long the running bar takes from one end to the other, in seconds.
    const PERIOD: f32 = 1.8;

    fn new(now: Instant) -> Self {
        Self {
            opened_at: now,
            has_figure: Slide::default(),
            from: 0.,
            to: 0.,
            changed_at: now,
        }
    }

    /// Has the bar fill the track up to `fraction`, unless it already does.
    fn fill(&mut self, fraction: f32, now: Instant) {
        self.has_figure.set_shown(true, true, now);
        let fraction = fraction.clamp(0., 1.);
        if fraction > self.to {
            self.from = self.filled(now);
            self.to = fraction;
            self.changed_at = now;
        }
    }

    /// How much is filled at `now`: quick at first, so that a figure that changes often is
    /// followed closely, and slow to arrive.
    fn filled(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.changed_at);
        let left = 1. - (elapsed.as_secs_f32() / Self::CHANGE.as_secs_f32()).min(1.);
        self.to - (self.to - self.from) * left.powi(3)
    }

    fn is_moving(&self, now: Instant) -> bool {
        self.has_figure.position(now) < 1.
            || now.saturating_duration_since(self.changed_at) < Self::CHANGE
    }

    /// Where the bar begins and ends on a track of length 1, and how visible it is. The running
    /// bar goes before the one that fills the track comes, which starts at the beginning.
    fn at(&self, now: Instant) -> (f32, f32, f32) {
        let (running, filling) = visibilities(self.has_figure.position(now));
        if filling > 0. {
            (0., self.filled(now), filling)
        } else {
            let seconds = now.saturating_duration_since(self.opened_at).as_secs_f32();
            let (tail, head) = Self::running_at(seconds);
            (tail, head, running)
        }
    }

    /// Where the running bar begins and ends, `seconds` after the window opened: its head starts
    /// out and slows down, and its tail follows.
    fn running_at(seconds: f32) -> (f32, f32) {
        const TAIL_STARTS: f32 = 0.35;
        let time = (seconds / Self::PERIOD).fract();
        let head = standard_curve(time / (1. - TAIL_STARTS));
        let tail = standard_curve((time - TAIL_STARTS) / (1. - TAIL_STARTS));
        (tail, head)
    }
}

/// Draws the [`Bar`] on its track.
struct ProgressTrack {
    progress: Bar,
    bar: ColorU,
    track: ColorU,
    size: Option<Vector2F>,
    origin: Option<Point>,
}

impl ProgressTrack {
    const HEIGHT: f32 = 4.;
    const RADIUS: CornerRadius = CornerRadius::with_all(Radius::Pixels(Self::HEIGHT / 2.));
}

impl Element for ProgressTrack {
    fn layout(
        &mut self,
        constraint: SizeConstraint,
        _: &mut LayoutContext,
        _: &AppContext,
    ) -> Vector2F {
        let size = vec2f(constraint.max.x(), Self::HEIGHT);
        self.size = Some(size);
        size
    }

    fn after_layout(&mut self, _: &mut AfterLayoutContext, _: &AppContext) {}

    fn paint(&mut self, origin: Vector2F, ctx: &mut PaintContext, _: &AppContext) {
        self.origin = Some(Point::from_vec2f(origin, ctx.scene.z_index()));
        let size = self.size.unwrap_or_default();
        ctx.scene
            .draw_rect_without_hit_recording(RectF::new(origin, size))
            .with_background(self.track)
            .with_corner_radius(Self::RADIUS);
        let now = Instant::now();
        let (tail, head, visibility) = self.progress.at(now);
        let bar = RectF::new(
            origin + vec2f(tail * size.x(), 0.),
            vec2f((head - tail) * size.x(), size.y()),
        );
        // Shorter than its round ends, it would not have its shape.
        if bar.width() >= Self::HEIGHT {
            ctx.scene
                .draw_rect_without_hit_recording(bar)
                .with_background(faded(self.bar, visibility))
                .with_corner_radius(Self::RADIUS);
        }
        if self.progress.is_moving(now) {
            ctx.repaint_after(FRAME);
        }
    }

    fn size(&self) -> Option<Vector2F> {
        self.size
    }

    fn origin(&self) -> Option<Point> {
        self.origin
    }

    fn dispatch_event(
        &mut self,
        _: &DispatchedEvent,
        _: &mut EventContext,
        _: &AppContext,
    ) -> bool {
        false
    }
}

#[cfg(test)]
#[path = "startup_window_tests.rs"]
mod tests;
