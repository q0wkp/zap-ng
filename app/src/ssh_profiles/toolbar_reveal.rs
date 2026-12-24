// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! How the session toolbar comes and goes while it is not kept in view: it comes forward
//! when the pointer moves onto the tab bar, stays while the pointer is on the tab bar or on
//! the toolbar itself, and leaves once the pointer has been away from both for a while. In a
//! tab with several panes the pointer moves only the toolbar of the pane group's focused
//! pane, so that one toolbar comes forward; when the focus goes to another pane, the pointer
//! counts as having left the first pane's toolbar. It slides down from under the tab bar when
//! it comes and back up when it leaves.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use instant::Instant;
use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::{Vector2F, vec2f};
use warpui::elements::{Element, Point};
use warpui::event::DispatchedEvent;
use warpui::{
    AfterLayoutContext, AppContext, ClipBounds, Event, EventContext, LayoutContext, PaintContext,
    SizeConstraint,
};

use crate::workspace::view::TAB_BAR_POSITION_ID;

/// How long the toolbar takes to slide into view or out of it.
const SLIDE: Duration = Duration::from_millis(250);
/// How often the toolbar is drawn anew while it slides.
const FRAME: Duration = Duration::from_millis(16);

/// Whether the pointer at `position` keeps the toolbar in view: on the tab bar, or on the
/// toolbar itself while it is out.
pub(super) fn pointer_in_zone(
    position: Vector2F,
    tab_bar: Option<RectF>,
    toolbar: Option<RectF>,
) -> bool {
    [tab_bar, toolbar]
        .into_iter()
        .flatten()
        .any(|rect| rect.contains_point(position))
}

/// Whether the pointer has brought the toolbar forward, and the wait before it leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Reveal {
    revealed: bool,
    /// Counts the pointer's comings and goings, so that a wait started before the pointer
    /// came back hides nothing.
    visit: u64,
}

impl Reveal {
    pub fn is_revealed(&self) -> bool {
        self.revealed
    }

    /// The pointer came onto the tab bar or the toolbar.
    pub fn pointer_entered(&mut self) {
        self.visit += 1;
        self.revealed = true;
    }

    /// The pointer left both: the toolbar stays until [`Self::hide_due`] is asked with the
    /// visit returned here, once the wait is over.
    pub fn pointer_left(&mut self) -> u64 {
        self.visit += 1;
        self.visit
    }

    /// The wait that started when the pointer left on `visit` is over: the toolbar leaves,
    /// unless the pointer has come back since. Says whether it left.
    pub fn hide_due(&mut self, visit: u64) -> bool {
        if self.visit == visit && self.revealed {
            self.revealed = false;
            true
        } else {
            false
        }
    }
}

/// How far a move has come at the share `time` of its duration (0 to 1), on the standard
/// curve of Material Design, `cubic-bezier(0.4, 0, 0.2, 1)`.
pub(super) fn standard_curve(time: f32) -> f32 {
    const X1: f32 = 0.4;
    const Y1: f32 = 0.;
    const X2: f32 = 0.2;
    const Y2: f32 = 1.;
    let bezier = |first: f32, second: f32, at: f32| {
        let rest = 1. - at;
        3. * rest * rest * at * first + 3. * rest * at * at * second + at * at * at
    };
    // The ends are exact: the search below only comes close to them.
    if time <= 0. {
        return 0.;
    }
    if time >= 1. {
        return 1.;
    }
    // The curve's parameter at which its x is `time`: x only grows, so halving finds it.
    let (mut low, mut high) = (0_f32, 1_f32);
    for _ in 0..24 {
        let middle = (low + high) / 2.;
        if bezier(X1, X2, middle) < time {
            low = middle;
        } else {
            high = middle;
        }
    }
    bezier(Y1, Y2, (low + high) / 2.)
}

/// Where the toolbar is on its way between hidden (0) and fully out (1).
#[derive(Clone, Copy, Debug)]
pub(super) struct Slide {
    shown: bool,
    /// Where it was when it last turned around.
    from: f32,
    /// When it last turned around; `None` before it ever moved.
    turned_at: Option<Instant>,
}

impl Default for Slide {
    fn default() -> Self {
        Self {
            shown: false,
            from: 0.,
            turned_at: None,
        }
    }
}

impl Slide {
    /// Sends the toolbar out or back from where it is at `now`; without animation it is
    /// there at once.
    pub fn set_shown(&mut self, shown: bool, animated: bool, now: Instant) {
        if !animated {
            self.shown = shown;
            self.turned_at = None;
        } else if self.shown != shown {
            self.from = self.position(now);
            self.shown = shown;
            self.turned_at = Some(now);
        }
    }

    fn target(&self) -> f32 {
        if self.shown { 1. } else { 0. }
    }

    /// How far out the toolbar is at `now`, on the standard curve both ways: a quick start
    /// and a long, soft arrival.
    pub fn position(&self, now: Instant) -> f32 {
        let target = self.target();
        let Some(turned_at) = self.turned_at else {
            return target;
        };
        let elapsed = now.saturating_duration_since(turned_at);
        if elapsed >= SLIDE {
            return target;
        }
        let eased = standard_curve(elapsed.as_secs_f32() / SLIDE.as_secs_f32());
        self.from + (target - self.from) * eased
    }

    pub fn is_moving(&self, now: Instant) -> bool {
        self.turned_at
            .is_some_and(|turned_at| now.saturating_duration_since(turned_at) < SLIDE)
    }
}

#[derive(Default)]
struct RevealState {
    /// Whether the pointer was on the tab bar or the toolbar at the last mouse event, and the
    /// toolbar's pane the focused one.
    pointer_inside: bool,
    slide: Slide,
}

/// What the toolbar's element keeps between frames: kept by the view, since the element is
/// built anew for each.
#[derive(Clone, Default)]
pub struct RevealHandle(Arc<Mutex<RevealState>>);

impl RevealHandle {
    fn with<T>(&self, read: impl FnOnce(&mut RevealState) -> T) -> T {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        read(&mut state)
    }
}

type PointerHandler = Box<dyn FnMut(&mut EventContext, bool)>;
type FocusedPaneCheck = Box<dyn Fn(&AppContext) -> bool>;

/// The toolbar lying over the top of the terminal: it draws `child` slid up out of its own
/// bounds by as much as it is hidden, and tells when the pointer comes onto the tab bar or
/// the toolbar and when it leaves both.
pub struct ToolbarReveal {
    child: Box<dyn Element>,
    handle: RevealHandle,
    shown: bool,
    animated: bool,
    in_focused_pane: FocusedPaneCheck,
    on_pointer: PointerHandler,
    size: Option<Vector2F>,
    origin: Option<Point>,
    /// Whether any of the child was drawn in this frame, so that it takes events.
    child_painted: bool,
}

impl ToolbarReveal {
    /// `shown` says whether the toolbar is to be in view now, `animated` whether it slides
    /// there or is there at once. `in_focused_pane` says whether the toolbar's pane is the
    /// focused one: it is asked at each mouse event, since the focus moves without the toolbar
    /// being built anew. `on_pointer` is called with whether the pointer is on the tab bar or
    /// the toolbar while the pane is focused, each time that changes.
    pub fn new(
        child: Box<dyn Element>,
        handle: RevealHandle,
        shown: bool,
        animated: bool,
        in_focused_pane: impl Fn(&AppContext) -> bool + 'static,
        on_pointer: impl FnMut(&mut EventContext, bool) + 'static,
    ) -> Self {
        Self {
            child,
            handle,
            shown,
            animated,
            in_focused_pane: Box::new(in_focused_pane),
            on_pointer: Box::new(on_pointer),
            size: None,
            origin: None,
            child_painted: false,
        }
    }

    fn bounds(&self) -> Option<RectF> {
        Some(RectF::new(self.origin?.xy(), self.size?))
    }
}

impl Element for ToolbarReveal {
    fn layout(
        &mut self,
        constraint: SizeConstraint,
        ctx: &mut LayoutContext,
        app: &AppContext,
    ) -> Vector2F {
        let (shown, animated) = (self.shown, self.animated);
        self.handle
            .with(|state| state.slide.set_shown(shown, animated, Instant::now()));
        let size = self.child.layout(constraint, ctx, app);
        self.size = Some(size);
        size
    }

    fn after_layout(&mut self, ctx: &mut AfterLayoutContext, app: &AppContext) {
        self.child.after_layout(ctx, app);
    }

    fn paint(&mut self, origin: Vector2F, ctx: &mut PaintContext, app: &AppContext) {
        self.origin = Some(Point::from_vec2f(origin, ctx.scene.z_index()));
        let now = Instant::now();
        let (position, moving) = self
            .handle
            .with(|state| (state.slide.position(now), state.slide.is_moving(now)));
        let size = self.size.unwrap_or_default();
        self.child_painted = position > 0.;
        if position >= 1. {
            self.child.paint(origin, ctx, app);
        } else if position > 0.
            && let Some(bounds) = self
                .origin
                .and_then(|origin| ctx.scene.visible_rect(origin, size))
        {
            // Only what has come out from under the tab bar shows.
            ctx.scene.start_layer(ClipBounds::BoundedBy(bounds));
            let hidden = (1. - position) * size.y();
            self.child.paint(origin - vec2f(0., hidden), ctx, app);
            ctx.scene.stop_layer();
        }
        if moving {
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
        event: &DispatchedEvent,
        ctx: &mut EventContext,
        app: &AppContext,
    ) -> bool {
        // Out of view, the toolbar's buttons take nothing.
        let handled = self.child_painted && self.child.dispatch_event(event, ctx, app);
        if let Event::MouseMoved { position, .. } = event.raw_event() {
            let tab_bar = ctx.element_position_by_id(TAB_BAR_POSITION_ID);
            let toolbar = self.bounds().filter(|_| self.shown);
            // A change of the focus redraws the window, which repeats the last mouse move: a
            // pointer at rest is judged anew too.
            let inside =
                pointer_in_zone(*position, tab_bar, toolbar) && (self.in_focused_pane)(app);
            let changed = self.handle.with(|state| {
                let changed = state.pointer_inside != inside;
                state.pointer_inside = inside;
                changed
            });
            if changed {
                (self.on_pointer)(ctx, inside);
            }
        }
        handled
    }
}

#[cfg(test)]
#[path = "toolbar_reveal_tests.rs"]
mod tests;
