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
fn without_a_figure_the_bar_runs_from_one_end_of_its_track_to_the_other() {
    let mut last = (0., 0.);
    for step in 0..100 {
        let (tail, head) = Bar::running_at(Bar::PERIOD * step as f32 / 100.);
        assert!(0. <= tail && tail <= head && head <= 1.);
        assert!(tail >= last.0 && head >= last.1);
        last = (tail, head);
    }
    assert!(last.0 > 0.95);
    // And starts over.
    let (tail, head) = Bar::running_at(Bar::PERIOD * 1.01);
    assert!(tail == 0. && head < 0.1);
}

#[test]
fn with_a_figure_the_bar_fills_and_never_goes_back() {
    let start = Instant::now();
    let after = |milliseconds: u64| start + Duration::from_millis(milliseconds);
    let mut bar = Bar::new(start);
    assert!(bar.is_moving(after(10_000)) && bar.at(after(500)).2 == 1.);

    bar.fill(0.25, after(1000));
    let mut last = 0.;
    for milliseconds in (1000..2000).step_by(16) {
        // Figures come before the bar has caught up with the one before, and one is too low.
        match milliseconds {
            1208 => bar.fill(0.5, after(milliseconds)),
            1304 => bar.fill(0.1, after(milliseconds)),
            _ => {}
        }
        let (tail, head, visibility) = bar.at(after(milliseconds));
        if visibility > 0. && milliseconds > 1130 {
            assert_eq!(tail, 0.);
            assert!(head >= last && head <= 0.5, "{head} after {last}");
            // Eased: no leap within a frame.
            assert!(last == 0. || head - last < 0.1);
            last = head;
        }
    }
    assert_eq!(bar.at(after(2000)), (0., 0.5, 1.));
    // It stands still then, and nothing is drawn anew.
    assert!(!bar.is_moving(after(2000)));
}

#[test]
fn a_text_goes_before_the_next_comes() {
    let start = Instant::now();
    let after = |milliseconds: u64| start + Duration::from_millis(milliseconds);
    let mut text = ChangingText::new("one".to_owned());
    assert_eq!(text.shown(start), ("one", 1.));
    text.change("one".to_owned(), start);
    assert!(!text.is_changing(start));

    text.change("two".to_owned(), start);
    assert_eq!(text.shown(start), ("one", 1.));
    assert_eq!(text.shown(after(100)).0, "one");
    // Before the second is seen a third takes its place.
    text.change("three".to_owned(), after(100));
    assert_eq!(text.shown(after(100)).0, "one");
    let (shown, visibility) = text.shown(after(200));
    assert_eq!(shown, "three");
    assert!(visibility > 0.5 && visibility < 0.7);
    // It goes from where it had come to.
    text.change("four".to_owned(), after(200));
    let (shown, now_visible) = text.shown(after(200));
    assert_eq!(shown, "three");
    assert!((now_visible - visibility).abs() < 0.01);
    assert_eq!(text.shown(after(500)), ("four", 1.));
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
