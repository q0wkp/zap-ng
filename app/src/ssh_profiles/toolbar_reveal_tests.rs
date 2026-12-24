// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::cell::Cell;
use std::rc::Rc;

use warpui::elements::{ConstrainedBox, Flex, ParentElement, Rect, SavePosition, Stack};
use warpui::platform::WindowStyle;
use warpui::{App, Entity, TypedActionView, View, ViewContext, ViewHandle, WindowId};

use super::*;

fn rect(x: f32, y: f32, width: f32, height: f32) -> RectF {
    RectF::new(vec2f(x, y), vec2f(width, height))
}

#[test]
fn the_pointer_on_the_tab_bar_or_the_toolbar_keeps_the_toolbar() {
    let tab_bar = Some(rect(0., 0., 800., 34.));
    let toolbar = Some(rect(0., 34., 800., 30.));
    assert!(pointer_in_zone(vec2f(400., 10.), tab_bar, toolbar));
    assert!(pointer_in_zone(vec2f(400., 50.), tab_bar, toolbar));
    // In the terminal below both.
    assert!(!pointer_in_zone(vec2f(400., 300.), tab_bar, toolbar));
}

#[test]
fn where_the_toolbar_lies_brings_nothing_forward_while_it_is_hidden() {
    let tab_bar = Some(rect(0., 0., 800., 34.));
    assert!(!pointer_in_zone(vec2f(400., 50.), tab_bar, None));
    assert!(pointer_in_zone(vec2f(400., 10.), tab_bar, None));
    // A window whose tab bar is hidden has no place that brings it forward.
    assert!(!pointer_in_zone(vec2f(400., 10.), None, None));
}

#[test]
fn the_toolbar_leaves_only_once_the_wait_is_over() {
    let mut reveal = Reveal::default();
    assert!(!reveal.is_revealed());
    reveal.pointer_entered();
    assert!(reveal.is_revealed());
    let visit = reveal.pointer_left();
    // Away, but the wait is not over.
    assert!(reveal.is_revealed());
    assert!(reveal.hide_due(visit));
    assert!(!reveal.is_revealed());
}

#[test]
fn the_pointer_coming_back_during_the_wait_keeps_the_toolbar() {
    let mut reveal = Reveal::default();
    reveal.pointer_entered();
    let first = reveal.pointer_left();
    reveal.pointer_entered();
    // The wait of the first leaving ends while the pointer is back.
    assert!(!reveal.hide_due(first));
    assert!(reveal.is_revealed());
    // It left again: only the wait of this leaving hides the toolbar.
    let second = reveal.pointer_left();
    assert!(!reveal.hide_due(first));
    assert!(reveal.is_revealed());
    assert!(reveal.hide_due(second));
    assert!(!reveal.is_revealed());
}

#[test]
fn the_toolbar_slides_out_and_back() {
    let start = Instant::now();
    let mut slide = Slide::default();
    // Hidden from the start, without moving.
    assert_eq!(slide.position(start), 0.);
    assert!(!slide.is_moving(start));

    slide.set_shown(true, true, start);
    assert_eq!(slide.position(start), 0.);
    assert!(slide.is_moving(start));
    let halfway = slide.position(start + SLIDE / 2);
    assert!(halfway > 0. && halfway < 1., "halfway out: {halfway}");
    assert_eq!(slide.position(start + SLIDE), 1.);
    assert!(!slide.is_moving(start + SLIDE));

    let leaving = start + SLIDE * 2;
    slide.set_shown(false, true, leaving);
    assert_eq!(slide.position(leaving), 1.);
    let halfway = slide.position(leaving + SLIDE / 2);
    assert!(halfway > 0. && halfway < 1., "halfway back: {halfway}");
    assert_eq!(slide.position(leaving + SLIDE), 0.);
}

#[test]
fn a_slide_turned_around_goes_on_from_where_it_is() {
    let start = Instant::now();
    let mut slide = Slide::default();
    slide.set_shown(true, true, start);
    let turn = start + SLIDE / 2;
    let reached = slide.position(turn);
    slide.set_shown(false, true, turn);
    // No jump to fully out before it goes back.
    assert_eq!(slide.position(turn), reached);
    assert!(slide.position(turn + SLIDE / 2) < reached);
    assert_eq!(slide.position(turn + SLIDE), 0.);
}

#[test]
fn asking_for_what_the_slide_already_does_starts_nothing() {
    let start = Instant::now();
    let mut slide = Slide::default();
    slide.set_shown(false, true, start);
    assert!(!slide.is_moving(start));
    slide.set_shown(true, true, start);
    // Each frame asks again while it slides.
    slide.set_shown(true, true, start + SLIDE / 2);
    assert_eq!(slide.position(start + SLIDE), 1.);
    assert!(!slide.is_moving(start + SLIDE));
}

#[test]
fn the_slide_follows_the_standard_curve() {
    assert_eq!(standard_curve(0.), 0.);
    assert!((standard_curve(1.) - 1.).abs() < 1e-4);
    // cubic-bezier(0.4, 0, 0.2, 1): most of the way after half the time, then a soft
    // arrival.
    assert!((standard_curve(0.25) - 0.2366).abs() < 0.01);
    assert!((standard_curve(0.5) - 0.7756).abs() < 0.01);
    assert!((standard_curve(0.75) - 0.9597).abs() < 0.01);
    let mut last = 0.;
    for step in 1..=100 {
        let now = standard_curve(step as f32 / 100.);
        assert!(now >= last, "the curve never goes back");
        last = now;
    }
}

#[test]
fn the_toolbar_leaves_as_it_came() {
    let start = Instant::now();
    let mut slide = Slide::default();
    slide.set_shown(true, true, start);
    let coming = slide.position(start + SLIDE / 4);
    let leaving_at = start + SLIDE * 2;
    slide.set_shown(false, true, leaving_at);
    let leaving = slide.position(leaving_at + SLIDE / 4);
    // The same time and the same curve both ways.
    assert!((coming - (1. - leaving)).abs() < 1e-4);
    assert!(!slide.is_moving(leaving_at + SLIDE));
}

#[test]
fn without_animation_the_toolbar_is_there_at_once_both_ways() {
    let start = Instant::now();
    let mut slide = Slide::default();
    slide.set_shown(true, false, start);
    assert_eq!(slide.position(start), 1.);
    assert!(!slide.is_moving(start));
    slide.set_shown(false, false, start);
    assert_eq!(slide.position(start), 0.);
    assert!(!slide.is_moving(start));
}

#[test]
fn turning_animation_off_ends_a_slide_under_way() {
    let start = Instant::now();
    let mut slide = Slide::default();
    slide.set_shown(true, true, start);
    let turn = start + SLIDE / 2;
    slide.set_shown(true, false, turn);
    assert_eq!(slide.position(turn), 1.);
    assert!(!slide.is_moving(turn));
}

#[test]
fn the_toolbar_keeps_a_tab_bar_in_view_until_it_has_slid_back() {
    let shown = || true;
    // It comes while the tab bar is shown, and keeps it when nothing else does.
    assert!(holds_tab_bar(false, true, false, shown));
    assert!(holds_tab_bar(true, true, false, || false));
    // On its way back it keeps it, and then lets go of it, whatever is shown.
    assert!(holds_tab_bar(true, false, true, shown));
    assert!(!holds_tab_bar(true, false, false, shown));
}

#[test]
fn the_toolbar_never_brings_a_hidden_tab_bar_out() {
    // A list opened from a toolbar that is out for a notice, the tab bar being hidden.
    assert!(!holds_tab_bar(false, true, false, || false));
    // A toolbar that did not hold the tab bar does not start to as it leaves.
    assert!(!holds_tab_bar(false, false, true, || true));
}

#[test]
fn only_a_toolbar_sliding_back_is_leaving() {
    let start = Instant::now();
    let mut slide = Slide::default();
    assert!(!slide.is_leaving(start));
    slide.set_shown(true, true, start);
    assert!(!slide.is_leaving(start + SLIDE / 2));
    let turn = start + SLIDE * 2;
    slide.set_shown(false, true, turn);
    assert!(slide.is_leaving(turn + SLIDE / 2));
    assert!(!slide.is_leaving(turn + SLIDE));
}

/// A window with a tab bar, 34 px high, over two panes side by side, each 400 px wide with a
/// toolbar of 30 px that is not kept in view. The left pane is 0, the right one 1.
struct TwoPanes {
    /// The focused pane: a third one, which has no toolbar, where it is neither of the two.
    focused: Rc<Cell<usize>>,
    reveals: [Reveal; 2],
    handles: [RevealHandle; 2],
    /// The visit whose wait runs since the pointer left each toolbar.
    waits: [Option<u64>; 2],
}

#[derive(Debug)]
struct PointerOver {
    pane: usize,
    inside: bool,
}

const ON_TAB_BAR: (f32, f32) = (600., 10.);
const ON_LEFT_TOOLBAR: (f32, f32) = (200., 50.);
const ON_RIGHT_TOOLBAR: (f32, f32) = (600., 50.);
const BELOW: (f32, f32) = (600., 400.);
const FILE_PANE: usize = 2;

impl Entity for TwoPanes {
    type Event = ();
}

impl View for TwoPanes {
    fn ui_name() -> &'static str {
        "TwoPanes"
    }

    fn render(&self, _: &AppContext) -> Box<dyn Element> {
        let block = |width: f32, height: f32| {
            ConstrainedBox::new(Rect::new().finish())
                .with_width(width)
                .with_height(height)
                .finish()
        };
        let mut panes = Flex::row();
        for pane in 0..2 {
            let focused = self.focused.clone();
            panes.add_child(
                ToolbarReveal::new(
                    block(400., 30.),
                    self.handles[pane].clone(),
                    self.reveals[pane].is_revealed(),
                    false,
                    move |_| focused.get() == pane,
                    move |ctx, inside| ctx.dispatch_typed_action(PointerOver { pane, inside }),
                )
                .finish(),
            );
        }
        let window = Flex::column()
            .with_child(SavePosition::new(block(800., 34.), TAB_BAR_POSITION_ID).finish())
            .with_child(panes.finish())
            .finish();
        // Only what a stack draws has its place saved.
        Stack::new().with_child(window).finish()
    }
}

impl TypedActionView for TwoPanes {
    type Action = PointerOver;

    fn handle_action(&mut self, action: &PointerOver, ctx: &mut ViewContext<Self>) {
        let reveal = &mut self.reveals[action.pane];
        self.waits[action.pane] = if action.inside {
            reveal.pointer_entered();
            None
        } else {
            Some(reveal.pointer_left())
        };
        ctx.notify();
    }
}

fn two_panes(app: &mut App, focused: usize) -> (WindowId, ViewHandle<TwoPanes>) {
    app.add_window(WindowStyle::NotStealFocus, |_| TwoPanes {
        focused: Rc::new(Cell::new(focused)),
        reveals: Default::default(),
        handles: Default::default(),
        waits: Default::default(),
    })
}

/// Draws the window anew, with the pointer at `position`.
fn point_at(
    app: &mut App,
    (window_id, panes): &(WindowId, ViewHandle<TwoPanes>),
    (x, y): (f32, f32),
) {
    let moved = Event::MouseMoved {
        position: vec2f(x, y),
        cmd: false,
        shift: false,
        is_synthetic: false,
    };
    app.update(|ctx| ctx.set_last_mouse_move_event(*window_id, moved));
    panes.update(app, |_, ctx| ctx.notify());
}

/// Moves the focus to `pane` and draws the window anew, the pointer staying where it is.
fn focus(app: &mut App, (_, panes): &(WindowId, ViewHandle<TwoPanes>), pane: usize) {
    panes.update(app, |panes, ctx| {
        panes.focused.set(pane);
        ctx.notify();
    });
}

/// Lets the waits that run come to their end.
fn waits_end(app: &mut App, (_, panes): &(WindowId, ViewHandle<TwoPanes>)) {
    panes.update(app, |panes, ctx| {
        for (reveal, wait) in panes.reveals.iter_mut().zip(&mut panes.waits) {
            if let Some(visit) = wait.take() {
                reveal.hide_due(visit);
            }
        }
        ctx.notify();
    });
}

fn revealed(app: &App, (_, panes): &(WindowId, ViewHandle<TwoPanes>)) -> [bool; 2] {
    panes.read(app, |panes, _| {
        panes.reveals.map(|reveal| reveal.is_revealed())
    })
}

#[test]
fn the_tab_bar_brings_forward_the_toolbar_of_the_focused_pane_alone() {
    App::test((), |mut app| async move {
        let window = two_panes(&mut app, 0);
        point_at(&mut app, &window, BELOW);
        assert_eq!(revealed(&app, &window), [false, false]);
        // The tab bar above the right pane is as good as that above the left one.
        point_at(&mut app, &window, ON_TAB_BAR);
        assert_eq!(revealed(&app, &window), [true, false]);
        // On the way to the toolbar and on it, it stays.
        point_at(&mut app, &window, ON_LEFT_TOOLBAR);
        waits_end(&mut app, &window);
        assert_eq!(revealed(&app, &window), [true, false]);
        point_at(&mut app, &window, BELOW);
        assert_eq!(revealed(&app, &window), [true, false]);
        waits_end(&mut app, &window);
        assert_eq!(revealed(&app, &window), [false, false]);
    })
}

#[test]
fn no_toolbar_comes_forward_while_a_pane_without_one_is_focused() {
    App::test((), |mut app| async move {
        let window = two_panes(&mut app, FILE_PANE);
        point_at(&mut app, &window, ON_TAB_BAR);
        assert_eq!(revealed(&app, &window), [false, false]);
        point_at(&mut app, &window, ON_RIGHT_TOOLBAR);
        assert_eq!(revealed(&app, &window), [false, false]);
    })
}

#[test]
fn the_focus_moving_under_a_pointer_at_rest_on_the_tab_bar_changes_the_toolbar() {
    App::test((), |mut app| async move {
        let window = two_panes(&mut app, 0);
        point_at(&mut app, &window, ON_TAB_BAR);
        focus(&mut app, &window, 1);
        // The left one waits as if the pointer had left it, the right one is there at once.
        assert_eq!(revealed(&app, &window), [true, true]);
        waits_end(&mut app, &window);
        assert_eq!(revealed(&app, &window), [false, true]);

        focus(&mut app, &window, FILE_PANE);
        waits_end(&mut app, &window);
        assert_eq!(revealed(&app, &window), [false, false]);
    })
}

#[test]
fn a_pane_focused_away_from_the_tab_bar_waits_for_the_pointers_next_visit() {
    App::test((), |mut app| async move {
        let window = two_panes(&mut app, 0);
        point_at(&mut app, &window, ON_TAB_BAR);
        point_at(&mut app, &window, ON_LEFT_TOOLBAR);
        focus(&mut app, &window, 1);
        assert_eq!(revealed(&app, &window), [true, false]);
        waits_end(&mut app, &window);
        assert_eq!(revealed(&app, &window), [false, false]);
        point_at(&mut app, &window, ON_TAB_BAR);
        assert_eq!(revealed(&app, &window), [false, true]);
    })
}

#[test]
fn the_focus_coming_back_during_the_wait_keeps_the_toolbar() {
    App::test((), |mut app| async move {
        let window = two_panes(&mut app, 0);
        point_at(&mut app, &window, ON_TAB_BAR);
        focus(&mut app, &window, 1);
        focus(&mut app, &window, 0);
        waits_end(&mut app, &window);
        assert_eq!(revealed(&app, &window), [true, false]);
    })
}

/// A window whose tab bar, 34 px high, is shown while it is hovered or the toolbar holds it.
/// Hidden, it leaves a strip of 12 px, and the pane below moves up.
struct HoverOnlyTabBar {
    /// Whether the tab bar counts as hovered, which it does for a while after the pointer left.
    hovered: Rc<Cell<bool>>,
    menu_open: bool,
    /// Whether the toolbar is out for a notice, not for the pointer or a list.
    notice: bool,
    animated: bool,
    reveal: Reveal,
    handle: RevealHandle,
    wait: Option<u64>,
}

#[derive(Debug)]
enum HoverOnlyAction {
    PointerOver(bool),
    HoldChanged,
}

const ON_TOOLBAR: (f32, f32) = (400., 50.);
/// Within the place of the tab bar and below the strip that stands for it while it is hidden.
const WHERE_THE_TAB_BAR_WAS: (f32, f32) = (400., 32.);

/// Where the pointer is said to be once it has left the window.
const OUT_OF_THE_WINDOW: (f32, f32) = (-10_000., -10_000.);

impl Entity for HoverOnlyTabBar {
    type Event = ();
}

impl View for HoverOnlyTabBar {
    fn ui_name() -> &'static str {
        "HoverOnlyTabBar"
    }

    fn render(&self, _: &AppContext) -> Box<dyn Element> {
        let block = |height: f32| {
            ConstrainedBox::new(Rect::new().finish())
                .with_width(800.)
                .with_height(height)
                .finish()
        };
        let wanted = self.reveal.is_revealed() || self.menu_open;
        let (hovered, handle) = (self.hovered.clone(), self.handle.clone());
        let toolbar = ToolbarReveal::new(
            block(30.),
            self.handle.clone(),
            wanted || self.notice,
            self.animated,
            |_| true,
            |ctx, inside| ctx.dispatch_typed_action(HoverOnlyAction::PointerOver(inside)),
        )
        .with_tab_bar(
            move |_| hovered.get() || handle.holds_tab_bar(),
            wanted,
            |ctx| ctx.dispatch_typed_action(HoverOnlyAction::HoldChanged),
        )
        .finish();
        let top = if self.shows_tab_bar() {
            SavePosition::new(block(34.), TAB_BAR_POSITION_ID).finish()
        } else {
            block(12.)
        };
        let window = Flex::column().with_child(top).with_child(toolbar).finish();
        Stack::new().with_child(window).finish()
    }
}

impl HoverOnlyTabBar {
    fn shows_tab_bar(&self) -> bool {
        self.hovered.get() || self.handle.holds_tab_bar()
    }
}

impl TypedActionView for HoverOnlyTabBar {
    type Action = HoverOnlyAction;

    fn handle_action(&mut self, action: &HoverOnlyAction, ctx: &mut ViewContext<Self>) {
        match action {
            HoverOnlyAction::PointerOver(true) => {
                self.reveal.pointer_entered();
                self.wait = None;
            }
            HoverOnlyAction::PointerOver(false) => self.wait = Some(self.reveal.pointer_left()),
            HoverOnlyAction::HoldChanged => {}
        }
        ctx.notify();
    }
}

type HoverOnlyWindow = (WindowId, ViewHandle<HoverOnlyTabBar>);

fn hover_only_tab_bar(app: &mut App, animated: bool) -> HoverOnlyWindow {
    app.add_window(WindowStyle::NotStealFocus, |_| HoverOnlyTabBar {
        hovered: Rc::new(Cell::new(false)),
        menu_open: false,
        notice: false,
        animated,
        reveal: Reveal::default(),
        handle: RevealHandle::default(),
        wait: None,
    })
}

/// Changes the window and draws it anew, with the pointer at `position`.
fn change(
    app: &mut App,
    (window_id, view): &HoverOnlyWindow,
    (x, y): (f32, f32),
    change: impl FnOnce(&mut HoverOnlyTabBar),
) {
    let moved = Event::MouseMoved {
        position: vec2f(x, y),
        cmd: false,
        shift: false,
        is_synthetic: false,
    };
    app.update(|ctx| ctx.set_last_mouse_move_event(*window_id, moved));
    view.update(app, |view, ctx| {
        change(view);
        ctx.notify();
    });
}

/// The wait since the pointer left the toolbar comes to its end.
fn wait_ends(view: &mut HoverOnlyTabBar) {
    let visit = view.wait.take().expect("the pointer has left");
    assert!(view.reveal.hide_due(visit));
}

/// Whether the tab bar is shown, and whether the pointer has the toolbar out.
fn in_view(app: &App, (_, view): &HoverOnlyWindow) -> (bool, bool) {
    view.read(app, |view, _| {
        (view.shows_tab_bar(), view.reveal.is_revealed())
    })
}

#[test]
fn the_tab_bar_stays_while_the_pointer_is_on_the_toolbar_and_leaves_with_it() {
    App::test((), |mut app| async move {
        let window = hover_only_tab_bar(&mut app, false);
        change(&mut app, &window, BELOW, |_| ());
        assert_eq!(in_view(&app, &window), (false, false));
        change(&mut app, &window, ON_TAB_BAR, |view| view.hovered.set(true));
        assert_eq!(in_view(&app, &window), (true, true));
        // The pointer goes on to the toolbar, and the tab bar counts as hovered no more.
        change(&mut app, &window, ON_TOOLBAR, |_| ());
        change(&mut app, &window, ON_TOOLBAR, |view| {
            view.hovered.set(false)
        });
        assert_eq!(in_view(&app, &window), (true, true));
        // Away from both, they wait together and leave together.
        change(&mut app, &window, BELOW, |_| ());
        assert_eq!(in_view(&app, &window), (true, true));
        change(&mut app, &window, BELOW, wait_ends);
        assert_eq!(in_view(&app, &window), (false, false));
    })
}

#[test]
fn the_tab_bar_waits_for_the_toolbar_to_slide_back() {
    App::test((), |mut app| async move {
        let window = hover_only_tab_bar(&mut app, true);
        change(&mut app, &window, ON_TAB_BAR, |view| view.hovered.set(true));
        change(&mut app, &window, BELOW, |view| view.hovered.set(false));
        change(&mut app, &window, BELOW, wait_ends);
        // The toolbar is on its way back.
        assert_eq!(in_view(&app, &window), (true, false));
        // The frames of the slide draw the window by themselves.
        warpui::r#async::Timer::after(SLIDE * 3).await;
        assert_eq!(in_view(&app, &window), (false, false));
    })
}

#[test]
fn an_open_list_keeps_the_tab_bar_wherever_the_pointer_is() {
    App::test((), |mut app| async move {
        let window = hover_only_tab_bar(&mut app, false);
        change(&mut app, &window, ON_TAB_BAR, |view| view.hovered.set(true));
        change(&mut app, &window, ON_TOOLBAR, |view| view.menu_open = true);
        change(&mut app, &window, BELOW, |view| view.hovered.set(false));
        change(&mut app, &window, BELOW, wait_ends);
        assert_eq!(in_view(&app, &window), (true, false));
        change(&mut app, &window, BELOW, |view| view.menu_open = false);
        assert_eq!(in_view(&app, &window), (false, false));
    })
}

#[test]
fn a_toolbar_out_while_the_tab_bar_is_hidden_does_not_bring_it() {
    App::test((), |mut app| async move {
        let window = hover_only_tab_bar(&mut app, false);
        change(&mut app, &window, BELOW, |view| view.notice = true);
        assert_eq!(in_view(&app, &window), (false, false));
        // On the toolbar, which lies below the strip, and with its menu open.
        change(&mut app, &window, (400., 30.), |view| view.menu_open = true);
        assert_eq!(in_view(&app, &window), (false, true));
    })
}

#[test]
fn the_place_of_a_hidden_tab_bar_brings_nothing_forward() {
    App::test((), |mut app| async move {
        let window = hover_only_tab_bar(&mut app, false);
        change(&mut app, &window, ON_TAB_BAR, |view| view.hovered.set(true));
        change(&mut app, &window, BELOW, |view| view.hovered.set(false));
        change(&mut app, &window, BELOW, wait_ends);
        assert_eq!(in_view(&app, &window), (false, false));
        change(&mut app, &window, WHERE_THE_TAB_BAR_WAS, |_| ());
        assert_eq!(in_view(&app, &window), (false, false));
    })
}

#[test]
fn a_pointer_that_leaves_the_window_leaves_the_toolbar_and_the_tab_bar() {
    App::test((), |mut app| async move {
        for left_from in [ON_TAB_BAR, ON_TOOLBAR] {
            let window = hover_only_tab_bar(&mut app, false);
            change(&mut app, &window, ON_TAB_BAR, |view| view.hovered.set(true));
            change(&mut app, &window, left_from, |_| ());
            change(&mut app, &window, OUT_OF_THE_WINDOW, |view| {
                view.hovered.set(false)
            });
            // The usual wait runs, and coming back during it keeps both.
            assert_eq!(in_view(&app, &window), (true, true));
            change(&mut app, &window, ON_TOOLBAR, |_| ());
            assert_eq!(window.1.read(&app, |view, _| view.wait), None);
            change(&mut app, &window, OUT_OF_THE_WINDOW, |_| ());
            change(&mut app, &window, OUT_OF_THE_WINDOW, wait_ends);
            assert_eq!(in_view(&app, &window), (false, false));
        }
    })
}

#[test]
fn an_open_list_keeps_the_toolbar_as_the_pointer_leaves_the_window() {
    App::test((), |mut app| async move {
        let window = hover_only_tab_bar(&mut app, false);
        change(&mut app, &window, ON_TAB_BAR, |view| view.hovered.set(true));
        change(&mut app, &window, ON_TOOLBAR, |view| view.menu_open = true);
        change(&mut app, &window, OUT_OF_THE_WINDOW, |view| {
            view.hovered.set(false)
        });
        change(&mut app, &window, OUT_OF_THE_WINDOW, wait_ends);
        // The pointer holds nothing any more, the list does.
        assert_eq!(in_view(&app, &window), (true, false));
        change(&mut app, &window, OUT_OF_THE_WINDOW, |view| {
            view.menu_open = false
        });
        assert_eq!(in_view(&app, &window), (false, false));
    })
}
