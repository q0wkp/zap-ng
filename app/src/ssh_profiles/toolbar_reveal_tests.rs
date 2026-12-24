// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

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
