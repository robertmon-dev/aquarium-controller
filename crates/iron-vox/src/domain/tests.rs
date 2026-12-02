use std::time::{Duration, Instant};

use super::*;

mod alarms;
mod faults;

const LIMITS: Thresholds = Thresholds {
    outage_after: Duration::from_secs(300),
    recovery_after: Duration::from_secs(120),
    stall_after: Duration::from_secs(60),
};

fn replay(readings: &[(u64, Option<Telemetry>)]) -> Vec<(u64, Notice)> {
    replay_with(LIMITS, readings)
}

fn replay_with(limits: Thresholds, readings: &[(u64, Option<Telemetry>)]) -> Vec<(u64, Notice)> {
    let start = Instant::now();
    let mut monitor = Monitor::default();
    let mut notices = Vec::new();
    for &(at, reading) in readings {
        let (next, notice) = monitor.observe(reading, start + Duration::from_secs(at), limits);
        monitor = next;
        notices.extend(notice.map(|notice| (at, notice)));
    }
    notices
}

const fn fresh(uptime_s: u64) -> Option<Telemetry> {
    Some(Telemetry::Fresh { uptime_s })
}

const EMPTY: Option<Telemetry> = Some(Telemetry::Missing);
const FAILED: Option<Telemetry> = None;

#[test]
fn an_empty_window_alerts_at_once() {
    assert_eq!(
        replay(&[(0, EMPTY), (30, EMPTY)]),
        [(0, Notice::TelemetryMissing)]
    );
}

#[test]
fn failing_queries_alert_only_after_the_outage_threshold() {
    assert_eq!(
        replay(&[
            (0, fresh(0)),
            (30, FAILED),
            (329, FAILED),
            (330, FAILED),
            (360, FAILED)
        ]),
        [(330, Notice::TelemetryMissing)]
    );
}

#[test]
fn a_successful_query_restarts_the_outage_clock() {
    assert_eq!(
        replay(&[(0, FAILED), (200, fresh(200)), (230, FAILED), (400, FAILED)]),
        []
    );
}

#[test]
fn recovery_needs_an_uninterrupted_fresh_period() {
    assert_eq!(
        replay(&[
            (0, EMPTY),
            (30, fresh(30)),
            (60, fresh(60)),
            (90, FAILED),
            (120, fresh(120)),
            (150, fresh(150)),
            (180, fresh(180)),
            (210, EMPTY),
            (240, fresh(240)),
            (300, fresh(300)),
            (359, fresh(359)),
            (360, fresh(360)),
        ]),
        [
            (0, Notice::TelemetryMissing),
            (360, Notice::TelemetryRestored)
        ]
    );
}

#[test]
fn a_single_sample_never_restores() {
    let mut readings = vec![(0, EMPTY)];
    readings.extend((30..=630).step_by(30).map(|at| (at, fresh(7))));
    assert_eq!(replay(&readings), [(0, Notice::TelemetryMissing)]);
}

#[test]
fn a_stalled_streak_is_not_resumed_by_a_later_sample() {
    assert_eq!(
        replay(&[
            (0, EMPTY),
            (30, fresh(1)),
            (90, fresh(1)),
            (150, fresh(1)),
            (200, fresh(2)),
            (260, fresh(3)),
            (319, fresh(4)),
            (320, fresh(5)),
        ]),
        [
            (0, Notice::TelemetryMissing),
            (320, Notice::TelemetryRestored)
        ]
    );
}

#[test]
fn advancing_samples_restore_exactly_after_the_recovery_period() {
    assert_eq!(
        replay(&[
            (0, EMPTY),
            (30, fresh(30)),
            (60, fresh(60)),
            (90, fresh(90)),
            (120, fresh(120)),
            (149, fresh(149)),
            (150, fresh(150)),
            (180, fresh(180)),
        ]),
        [
            (0, Notice::TelemetryMissing),
            (150, Notice::TelemetryRestored)
        ]
    );
}

#[test]
fn a_zero_recovery_period_restores_on_the_first_sample() {
    let limits = Thresholds {
        recovery_after: Duration::ZERO,
        ..LIMITS
    };
    assert_eq!(
        replay_with(limits, &[(0, EMPTY), (30, fresh(1))]),
        [
            (0, Notice::TelemetryMissing),
            (30, Notice::TelemetryRestored)
        ]
    );
}
