// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

use std::time::Duration;

use ai::agent::action_result::LrcProcessState;
use instant::Instant;
use warp_terminal::model::BlockId;

use super::super::{LrcActivityMonitor, PidSample, ProcessSample};
use super::{StallDetector, StallObservation, StallPolicy};

const POLICY: StallPolicy = StallPolicy::capped_at(Duration::from_secs(120));

fn observation(output: &str) -> StallObservation {
    StallObservation {
        output: output.to_owned(),
        is_alt_screen_active: false,
        process_idle: None,
    }
}

fn full_screen(output: &str) -> StallObservation {
    StallObservation {
        is_alt_screen_active: true,
        ..observation(output)
    }
}

fn with_process_idle(output: &str, process_idle: Duration) -> StallObservation {
    StallObservation {
        process_idle: Some(process_idle),
        ..observation(output)
    }
}

#[test]
fn the_policy_has_the_documented_thresholds() {
    assert_eq!(POLICY.alt_screen_grace, Duration::from_secs(5));
    assert_eq!(POLICY.quiet_period, Duration::from_secs(60));
    assert_eq!(POLICY.max_wait, Duration::from_secs(120));
    assert!(POLICY.check_interval < POLICY.alt_screen_grace);
}

#[test]
fn output_that_stops_changing_is_a_stall() {
    let start = Instant::now();
    let mut detector = StallDetector::new(POLICY, start);

    assert!(!detector.has_stalled(observation("Password: "), start));
    assert!(!detector.has_stalled(
        observation("Password: "),
        start + POLICY.quiet_period - Duration::from_secs(1),
    ));
    assert!(detector.has_stalled(observation("Password: "), start + POLICY.quiet_period));
}

#[test]
fn a_command_that_keeps_printing_is_not_a_stall() {
    let start = Instant::now();
    let mut detector = StallDetector::new(POLICY, start);

    for step in 0..10 {
        let now = start + POLICY.quiet_period / 2 * step;
        assert!(!detector.has_stalled(observation(&format!("line {step}")), now));
    }
}

#[test]
fn a_silent_command_with_a_busy_process_tree_is_not_a_stall() {
    let start = Instant::now();
    let mut detector = StallDetector::new(POLICY, start);

    // A compile step: nothing printed for five minutes, CPU time at every sample.
    for step in 0..=30 {
        let now = start + Duration::from_secs(10) * step;
        assert!(!detector.has_stalled(
            with_process_idle("Compiling zap-ng", Duration::from_secs(3)),
            now
        ));
    }
}

#[test]
fn a_silent_command_with_an_idle_process_tree_is_a_stall() {
    let start = Instant::now();
    let mut detector = StallDetector::new(POLICY, start);

    assert!(!detector.has_stalled(with_process_idle("Continue? [y/N] ", Duration::ZERO), start));
    // The process tree must have been idle for the whole period too.
    assert!(!detector.has_stalled(
        with_process_idle("Continue? [y/N] ", POLICY.quiet_period / 2),
        start + POLICY.quiet_period,
    ));
    assert!(detector.has_stalled(
        with_process_idle("Continue? [y/N] ", POLICY.quiet_period),
        start + POLICY.quiet_period * 2,
    ));
}

#[test]
fn a_full_screen_program_is_a_stall_after_the_grace_period() {
    let start = Instant::now();
    let mut detector = StallDetector::new(POLICY, start);

    assert!(!detector.has_stalled(full_screen(""), start));
    assert!(!detector.has_stalled(
        full_screen(""),
        start + POLICY.alt_screen_grace - Duration::from_secs(1),
    ));
    assert!(detector.has_stalled(full_screen(""), start + POLICY.alt_screen_grace));
}

#[test]
fn a_busy_full_screen_program_is_a_stall_too() {
    let start = Instant::now();
    let mut detector = StallDetector::new(POLICY, start);
    let busy = |output: &str| StallObservation {
        process_idle: Some(Duration::ZERO),
        ..full_screen(output)
    };

    assert!(!detector.has_stalled(busy("frame 1"), start));
    assert!(detector.has_stalled(busy("frame 2"), start + POLICY.alt_screen_grace));
}

#[test]
fn passing_through_the_alternate_screen_is_not_a_stall() {
    let start = Instant::now();
    let mut detector = StallDetector::new(POLICY, start);

    assert!(!detector.has_stalled(full_screen("a"), start));
    assert!(!detector.has_stalled(observation("b"), start + Duration::from_secs(1)));
    // Entering it again starts the grace period again.
    assert!(!detector.has_stalled(
        full_screen("b"),
        start + POLICY.alt_screen_grace + Duration::from_secs(1),
    ));
}

fn sample(cpu_ms: u64) -> ProcessSample {
    ProcessSample {
        per_pid: vec![PidSample {
            pid: 100,
            cpu_ms,
            io_write_bytes: 0,
        }],
        state: LrcProcessState::Sleeping,
    }
}

#[test]
fn idle_time_is_unknown_until_the_command_was_sampled() {
    let monitor = LrcActivityMonitor::new();
    let block_id = BlockId::new();

    monitor.set_monitoring_enabled(false);
    assert_eq!(monitor.idle_time(&block_id), None);
    assert!(monitor.state.lock().blocks.is_empty());

    monitor.set_monitoring_enabled(true);
    assert_eq!(monitor.idle_time(&block_id), None);
    // Asking registers the command, so the sampler starts observing it.
    assert!(monitor.state.lock().blocks.contains_key(&block_id));
}

#[test]
fn idle_time_leaves_the_next_report_whole() {
    let monitor = LrcActivityMonitor::new();
    monitor.set_monitoring_enabled(true);
    let block_id = BlockId::new();
    assert_eq!(monitor.idle_time(&block_id), None);

    let start = Instant::now();
    {
        let mut state = monitor.state.lock();
        let activity = state.blocks.get_mut(&block_id).expect("registered");
        activity.apply_sample(sample(1_000), start);
        activity.apply_sample(sample(1_400), start);
    }

    assert!(monitor.idle_time(&block_id).is_some());
    assert!(monitor.idle_time(&block_id).is_some());
    let report = monitor
        .report(&block_id)
        .expect("a sampled command reports");
    assert_eq!(
        report.process.expect("process tier").cpu_time_delta,
        Duration::from_millis(400)
    );
}
