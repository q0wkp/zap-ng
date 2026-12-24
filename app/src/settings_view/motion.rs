// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! Elements that move from one state to the next. Each keeps where it is in a handle that the
//! view holds, since the elements are built anew whenever the view renders. What is shown for
//! the first time stands where it belongs at once.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use instant::Instant;
use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::{Vector2F, vec2f};
use warp_core::ui::theme::Fill;
use warpui::elements::{CornerRadius, Element, Point, Radius};
use warpui::event::DispatchedEvent;
use warpui::{
    AfterLayoutContext, AppContext, ClipBounds, EventContext, LayoutContext, PaintContext,
    SizeConstraint,
};

use crate::ssh_profiles::standard_curve;

/// How long a move takes.
const MOVE: Duration = Duration::from_millis(250);
/// How often a moving element is drawn anew.
const FRAME: Duration = Duration::from_millis(16);

/// A value on its way to another one.
#[derive(Clone, Copy, Debug)]
struct Eased {
    from: f32,
    to: f32,
    /// When it last set out; `None` while it has not moved yet.
    since: Option<Instant>,
}

impl Eased {
    fn at_rest(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            since: None,
        }
    }

    fn move_to(&mut self, value: f32, now: Instant) {
        if value != self.to {
            *self = Self {
                from: self.value(now),
                to: value,
                since: Some(now),
            };
        }
    }

    fn value(&self, now: Instant) -> f32 {
        let Some(since) = self.since else {
            return self.to;
        };
        let elapsed = now.saturating_duration_since(since);
        let eased = standard_curve(elapsed.as_secs_f32() / MOVE.as_secs_f32());
        self.from + (self.to - self.from) * eased
    }

    fn is_moving(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|since| now.saturating_duration_since(since) < MOVE)
    }
}

/// Where a [`Collapse`] or a [`ProgressBar`] is, kept by the view.
#[derive(Clone, Debug, Default)]
pub(super) struct EasedHandle(Arc<Mutex<Option<Eased>>>);

impl EasedHandle {
    /// Sends the value to `target`. Returns where it is now and whether it is still moving.
    fn move_to(&self, target: f32) -> (f32, bool) {
        let now = Instant::now();
        let Ok(mut eased) = self.0.lock() else {
            return (target, false);
        };
        let eased = eased.get_or_insert_with(|| Eased::at_rest(target));
        eased.move_to(target, now);
        (eased.value(now), eased.is_moving(now))
    }
}

/// Opens to the height of its child and closes to nothing, with what lies below it moving
/// along.
pub(super) struct Collapse {
    child: Box<dyn Element>,
    is_open: bool,
    handle: EasedHandle,
    share: f32,
    is_moving: bool,
    size: Option<Vector2F>,
    origin: Option<Point>,
}

impl Collapse {
    pub(super) fn new(child: Box<dyn Element>, is_open: bool, handle: EasedHandle) -> Self {
        Self {
            child,
            is_open,
            handle,
            share: 0.,
            is_moving: false,
            size: None,
            origin: None,
        }
    }
}

impl Element for Collapse {
    fn layout(
        &mut self,
        constraint: SizeConstraint,
        ctx: &mut LayoutContext,
        app: &AppContext,
    ) -> Vector2F {
        (self.share, self.is_moving) = self.handle.move_to(if self.is_open { 1. } else { 0. });
        let child = self.child.layout(constraint, ctx, app);
        let size = vec2f(child.x(), child.y() * self.share);
        self.size = Some(size);
        size
    }

    fn after_layout(&mut self, ctx: &mut AfterLayoutContext, app: &AppContext) {
        self.child.after_layout(ctx, app);
    }

    fn paint(&mut self, origin: Vector2F, ctx: &mut PaintContext, app: &AppContext) {
        let place = Point::from_vec2f(origin, ctx.scene.z_index());
        self.origin = Some(place);
        if self.share >= 1. {
            self.child.paint(origin, ctx, app);
        } else if self.share > 0.
            && let Some(bounds) = ctx.scene.visible_rect(place, self.size.unwrap_or_default())
        {
            ctx.scene.start_layer(ClipBounds::BoundedBy(bounds));
            self.child.paint(origin, ctx, app);
            ctx.scene.stop_layer();
        }
        if self.is_moving {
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
        self.is_open && self.child.origin().is_some() && self.child.dispatch_event(event, ctx, app)
    }
}

/// What a [`SlideIn`] shows and how far it has come in, kept by the view.
#[derive(Clone, Debug, Default)]
pub(super) struct SlideInHandle(Arc<Mutex<Option<(u8, Eased)>>>);

impl SlideInHandle {
    fn show(&self, content: u8) -> (f32, bool) {
        let now = Instant::now();
        let Ok(mut state) = self.0.lock() else {
            return (1., false);
        };
        let (shown, eased) = state.get_or_insert_with(|| (content, Eased::at_rest(1.)));
        if *shown != content {
            *shown = content;
            *eased = Eased::at_rest(0.);
            eased.move_to(1., now);
        }
        (eased.value(now), eased.is_moving(now))
    }
}

/// Lets its child come up into place when it is another than before, which `content` tells.
pub(super) struct SlideIn {
    child: Box<dyn Element>,
    content: u8,
    handle: SlideInHandle,
    origin: Option<Point>,
}

impl SlideIn {
    pub(super) fn new(child: Box<dyn Element>, content: u8, handle: SlideInHandle) -> Self {
        Self {
            child,
            content,
            handle,
            origin: None,
        }
    }
}

impl Element for SlideIn {
    fn layout(
        &mut self,
        constraint: SizeConstraint,
        ctx: &mut LayoutContext,
        app: &AppContext,
    ) -> Vector2F {
        self.child.layout(constraint, ctx, app)
    }

    fn after_layout(&mut self, ctx: &mut AfterLayoutContext, app: &AppContext) {
        self.child.after_layout(ctx, app);
    }

    fn paint(&mut self, origin: Vector2F, ctx: &mut PaintContext, app: &AppContext) {
        let place = Point::from_vec2f(origin, ctx.scene.z_index());
        self.origin = Some(place);
        let (share, is_moving) = self.handle.show(self.content);
        if !is_moving {
            self.child.paint(origin, ctx, app);
            return;
        }
        let size = self.child.size().unwrap_or_default();
        if let Some(bounds) = ctx.scene.visible_rect(place, size) {
            ctx.scene.start_layer(ClipBounds::BoundedBy(bounds));
            let below = (1. - share) * size.y();
            self.child.paint(origin + vec2f(0., below), ctx, app);
            ctx.scene.stop_layer();
        }
        ctx.repaint_after(FRAME);
    }

    fn size(&self) -> Option<Vector2F> {
        self.child.size()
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
        self.child.origin().is_some() && self.child.dispatch_event(event, ctx, app)
    }
}

/// A bar that fills from the left, as wide as it may be.
pub(super) struct ProgressBar {
    /// How much is done, 0 to 1.
    share: f32,
    fill: Fill,
    track: Fill,
    handle: EasedHandle,
    size: Option<Vector2F>,
    origin: Option<Point>,
}

impl ProgressBar {
    const HEIGHT: f32 = 4.;

    pub(super) fn new(share: f32, fill: Fill, track: Fill, handle: EasedHandle) -> Self {
        Self {
            share: share.clamp(0., 1.),
            fill,
            track,
            handle,
            size: None,
            origin: None,
        }
    }
}

impl Element for ProgressBar {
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
        let corners = CornerRadius::with_all(Radius::Pixels(Self::HEIGHT / 2.));
        ctx.scene
            .draw_rect_without_hit_recording(RectF::new(origin, size))
            .with_background(self.track)
            .with_corner_radius(corners);
        let (share, is_moving) = self.handle.move_to(self.share);
        let filled = size.x() * share;
        // Narrower than its round ends, the fill would be no bar.
        if filled >= Self::HEIGHT {
            ctx.scene
                .draw_rect_without_hit_recording(RectF::new(origin, vec2f(filled, size.y())))
                .with_background(self.fill)
                .with_corner_radius(corners);
        }
        if is_moving {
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
#[path = "motion_tests.rs"]
mod tests;
