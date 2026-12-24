// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn a_value_moves_from_where_it_is_and_arrives() {
    let start = Instant::now();
    let mut eased = Eased::at_rest(0.);
    assert!(!eased.is_moving(start));

    eased.move_to(1., start);
    let halfway = start + MOVE / 2;
    let value = eased.value(halfway);
    assert!(value > 0. && value < 1., "{value}");

    // Turned around on its way, it does not jump.
    eased.move_to(0., halfway);
    assert_eq!(eased.value(halfway), value);
    assert!(eased.is_moving(halfway));
    assert_eq!(eased.value(halfway + MOVE), 0.);
    assert!(!eased.is_moving(halfway + MOVE));
}

#[test]
fn what_is_shown_first_does_not_move() {
    assert_eq!(EasedHandle::default().move_to(0.4), (0.4, false));

    let slide = SlideInHandle::default();
    assert_eq!(slide.show(1), (1., false));
    // Another content comes in from the start.
    let (share, is_moving) = slide.show(2);
    assert!(is_moving && share < 1., "{share}");
}
