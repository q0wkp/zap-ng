// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: MIT AND AGPL-3.0-only

use objc2::rc::Retained;
use objc2_app_kit::NSEvent;
use warpui_core::Event;
use warpui_core::event::KeyEventDetails;
use warpui_core::keymap::Keystroke;

use super::{from_native, native_key_event};

fn tab_down(shift: bool, is_repeat: bool) -> Event {
    Event::KeyDown {
        keystroke: Keystroke {
            shift,
            key: "tab".to_owned(),
            ..Default::default()
        },
        chars: if shift { "\u{19}" } else { "\t" }.to_owned(),
        details: KeyEventDetails {
            is_repeat,
            ..Default::default()
        },
        is_composing: false,
    }
}

fn tab_up() -> Event {
    Event::KeyUp {
        keystroke: Keystroke::parse("tab").unwrap(),
    }
}

fn convert(native: Retained<NSEvent>) -> Event {
    // SAFETY: a valid key event built by AppKit.
    unsafe { from_native(Retained::as_ptr(&native) as cocoa::base::id, None, false) }
        .expect("a key event converts")
}

#[test]
fn a_native_tab_press_converts_to_a_key_down() {
    let Event::KeyDown {
        keystroke,
        chars,
        details,
        ..
    } = convert(native_key_event(&tab_down(false, false), 0).unwrap())
    else {
        panic!("expected a key down");
    };
    assert_eq!(keystroke, Keystroke::parse("tab").unwrap());
    assert_eq!(chars, "\t");
    assert!(!details.is_repeat);
}

#[test]
fn a_native_repeat_of_tab_keeps_its_repeat_flag() {
    let Event::KeyDown { details, .. } =
        convert(native_key_event(&tab_down(false, true), 0).unwrap())
    else {
        panic!("expected a key down");
    };
    assert!(details.is_repeat);
}

#[test]
fn a_native_release_of_tab_converts_to_a_key_up() {
    let Event::KeyUp { keystroke } = convert(native_key_event(&tab_up(), 0).unwrap()) else {
        panic!("expected a key up");
    };
    assert_eq!(keystroke, Keystroke::parse("tab").unwrap());
}

#[test]
fn a_native_shift_tab_converts_to_shift_tab() {
    let Event::KeyDown { keystroke, .. } =
        convert(native_key_event(&tab_down(true, false), 0).unwrap())
    else {
        panic!("expected a key down");
    };
    assert_eq!(keystroke, Keystroke::parse("shift-tab").unwrap());
}

#[test]
fn only_tab_has_a_native_form() {
    let enter = Event::KeyDown {
        keystroke: Keystroke::parse("enter").unwrap(),
        chars: "\r".to_owned(),
        details: KeyEventDetails::default(),
        is_composing: false,
    };
    assert!(native_key_event(&enter, 0).is_none());
}
