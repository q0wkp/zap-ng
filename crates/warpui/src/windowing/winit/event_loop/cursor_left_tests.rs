// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use warpui_core::elements::{
    ConstrainedBox, Hoverable, MouseStateHandle, ParentElement, Rect, Stack,
};
use warpui_core::platform::WindowStyle;
use warpui_core::{App, Element, Entity, TypedActionView, View, ViewHandle};

use super::*;

fn window_state() -> WindowState {
    WindowState::new(WindowId::new())
}

/// The event the elements get as the pointer leaves the window in `state`.
fn leave(state: &WindowState) -> Option<crate::Event> {
    convert_cursor_left(state).map(|event| match event {
        ConvertedEvent::Event(event) => event,
        _ => panic!("the elements get an event"),
    })
}

#[test]
fn a_pointer_that_left_is_over_nothing() {
    let mut state = window_state();
    state.last_cursor_position = LogicalPosition::new(120., 20.);
    state.modifiers = keyboard::ModifiersState::SHIFT;
    let Some(crate::Event::MouseMoved {
        position,
        cmd,
        shift,
        is_synthetic,
    }) = leave(&state)
    else {
        panic!("the pointer moves away");
    };
    let screen = RectF::new(vec2f(-5_000., -5_000.), vec2f(20_000., 20_000.));
    assert!(!screen.contains_point(position));
    assert!(shift && !cmd && !is_synthetic);
    // Where files dropped on the window are taken to land.
    assert_eq!(state.last_cursor_position, LogicalPosition::new(120., 20.));
}

#[test]
fn a_drag_goes_on_outside_the_window() {
    let mut state = window_state();
    state.current_mouse_button_pressed = Some(MouseButton::Left);
    assert!(leave(&state).is_none());
    // No other button drags anything.
    state.current_mouse_button_pressed = Some(MouseButton::Right);
    assert!(leave(&state).is_some());
}

/// A window with one element, 100 px wide and high, in its corner.
#[derive(Default)]
struct Corner {
    mouse_state: MouseStateHandle,
}

impl Entity for Corner {
    type Event = ();
}

impl View for Corner {
    fn ui_name() -> &'static str {
        "Corner"
    }

    fn render(&self, _: &AppContext) -> Box<dyn Element> {
        let element = Hoverable::new(self.mouse_state.clone(), |_| {
            ConstrainedBox::new(Rect::new().finish())
                .with_width(100.)
                .with_height(100.)
                .finish()
        });
        Stack::new().with_child(element.finish()).finish()
    }
}

impl TypedActionView for Corner {
    type Action = ();
}

/// Gives the window `event` as the event loop does.
fn dispatch(app: &mut App, window_id: WindowId, event: crate::Event) {
    app.update(|ctx| {
        let window = ctx
            .windows()
            .platform_window(window_id)
            .expect("the window is open");
        (window.callbacks().event_callback)(event, ctx);
    });
}

fn is_hovered(app: &App, view: &ViewHandle<Corner>) -> bool {
    view.read(app, |view, _| {
        view.mouse_state
            .lock()
            .is_ok_and(|state| state.is_hovered())
    })
}

#[test]
fn a_hover_ends_as_the_pointer_leaves_and_no_redraw_brings_it_back() {
    let move_onto_it = crate::Event::MouseMoved {
        position: vec2f(50., 50.),
        cmd: false,
        shift: false,
        is_synthetic: false,
    };
    App::test((), |mut app| async move {
        let (window_id, view) = app.add_window(WindowStyle::NotStealFocus, |_| Corner::default());
        view.update(&mut app, |_, ctx| ctx.notify());
        dispatch(&mut app, window_id, move_onto_it.clone());
        assert!(is_hovered(&app, &view));

        let left = leave(&window_state()).expect("the pointer moves away");
        dispatch(&mut app, window_id, left);
        assert!(!is_hovered(&app, &view));
        // A redraw repeats the last move.
        view.update(&mut app, |_, ctx| ctx.notify());
        assert!(!is_hovered(&app, &view));

        dispatch(&mut app, window_id, move_onto_it);
        assert!(is_hovered(&app, &view));
    });
}
