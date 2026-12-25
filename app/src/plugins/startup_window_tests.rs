// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use super::*;

#[test]
fn what_a_state_shows_goes_before_the_other_state_comes() {
    assert_eq!(visibilities(0.), (1., 0.));
    assert_eq!(visibilities(0.25), (0.5, 0.));
    assert_eq!(visibilities(0.5), (0., 0.));
    assert_eq!(visibilities(0.75), (0., 0.5));
    assert_eq!(visibilities(1.), (0., 1.));
}

#[test]
fn the_bar_runs_from_one_end_of_its_track_to_the_other() {
    let mut last = (0., 0.);
    for step in 0..100 {
        let (tail, head) = ProgressTrack::bar_at(ProgressTrack::PERIOD * step as f32 / 100.);
        assert!(0. <= tail && tail <= head && head <= 1.);
        assert!(tail >= last.0 && head >= last.1);
        last = (tail, head);
    }
    assert!(last.0 > 0.95);
    // And starts over.
    let (tail, head) = ProgressTrack::bar_at(ProgressTrack::PERIOD * 1.01);
    assert!(tail == 0. && head < 0.1);
}

#[test]
fn the_window_is_in_the_middle_of_the_screen_in_use() {
    let second_screen = RectF::new(vec2f(1920., 100.), vec2f(1280., 1024.));
    assert_eq!(
        centered(second_screen, vec2f(480., 192.)),
        RectF::new(vec2f(2320., 516.), vec2f(480., 192.))
    );
}

#[test]
fn the_first_screen_is_taken_while_none_is_in_use() {
    let first = RectF::new(vec2f(0., 0.), vec2f(1920., 1080.));
    let second = RectF::new(vec2f(1920., 100.), vec2f(1280., 1024.));
    let none = RectF::new(vec2f(0., 0.), vec2f(1280., 800.));
    assert_eq!(screen_in_use(second, &[first, second]), second);
    assert_eq!(screen_in_use(none, &[first, second]), first);
    assert_eq!(screen_in_use(none, &[]), none);
}

#[test]
fn the_window_grows_with_the_font_and_never_shrinks() {
    let title_bar = vec2f(0., TITLE_BAR_HEIGHT);
    assert_eq!(window_size(8.) - title_bar, vec2f(480., 192.));
    assert_eq!(window_size(12.) - title_bar, vec2f(480., 192.));
    assert_eq!(window_size(18.) - title_bar, vec2f(720., 288.));
}
