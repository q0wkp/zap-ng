// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::time::Duration;

use instant::Instant;

use super::BurstLimit;

const PERIOD: Duration = Duration::from_millis(16);

#[test]
fn a_burst_passes_without_waiting() {
    let now = Instant::now();
    let mut limit = BurstLimit::new(PERIOD, 3);
    for _ in 0..3 {
        assert_eq!(limit.wait(now), Duration::ZERO);
        limit.pass(now);
    }
    assert_eq!(limit.wait(now), PERIOD);
}

#[test]
fn steady_items_pass_once_a_period() {
    let start = Instant::now();
    let mut now = start;
    let mut limit = BurstLimit::new(PERIOD, 3);
    for _ in 0..103 {
        now += limit.wait(now);
        limit.pass(now);
    }
    assert_eq!(now - start, PERIOD * 100);
}

#[test]
fn the_burst_is_available_again_after_a_rest() {
    let start = Instant::now();
    let mut limit = BurstLimit::new(PERIOD, 3);
    for _ in 0..3 {
        limit.pass(start);
    }
    let later = start + PERIOD * 3;
    for _ in 0..3 {
        assert_eq!(limit.wait(later), Duration::ZERO);
        limit.pass(later);
    }
    assert_eq!(limit.wait(later), PERIOD);
}
