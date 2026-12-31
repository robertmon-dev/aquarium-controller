use std::time::{Duration, Instant};

use super::*;

mod alarms;
mod debug;
mod faults;
mod incidents;

const DRY: Flood = Flood {
    under_reservoir: false,
    under_sump: false,
    unlocated: false,
    latched: false,
};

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

#[test]
fn debug_notices_belong_to_the_debug_topic() {
    for notice in [
        Notice::DebugEntered,
        Notice::DebugLeft,
        Notice::DebugReminder,
    ] {
        assert_eq!(notice.topic(), Topic::Debug);
    }
    assert_eq!(Topic::Debug.as_str(), "debug");
    assert!(Topic::ALL.contains(&Topic::Debug));
}

#[test]
fn debug_notices_explain_what_is_not_controlled() {
    assert_eq!(
        Alert::from(Notice::DebugEntered).message(),
        "Controller is in Debug mode: circulation, heaters and CO2 are not controlled."
    );
    assert_eq!(
        Alert::from(Notice::DebugLeft).message(),
        "Controller is back in Normal mode."
    );
}

#[test]
fn a_debug_reminder_tells_how_long_debug_has_lasted() {
    let alert = Alert {
        notice: Notice::DebugReminder,
        celsius: None,
        subject: Subject::new("135"),
        debug: true,
    };
    assert_eq!(
        alert.message(),
        "Controller is still in Debug mode, for 2 h 15 min."
    );
    let short = Alert {
        subject: Subject::new("45"),
        ..alert
    };
    assert_eq!(
        short.message(),
        "Controller is still in Debug mode, for 45 min."
    );
}

#[test]
fn notices_keep_their_wire_names() {
    assert_eq!(
        serde_json::to_value(Notice::DebugEntered).unwrap(),
        "debug_entered"
    );
    assert_eq!(
        serde_json::to_value(Notice::DebugLeft).unwrap(),
        "debug_left"
    );
    assert_eq!(
        serde_json::to_value(Notice::DebugReminder).unwrap(),
        "debug_reminder"
    );
}

#[test]
fn leak_sentences_name_the_flooded_probe() {
    let message = |notice: Notice, subject: Option<&str>| {
        Alert {
            notice,
            celsius: None,
            subject: subject.and_then(Subject::new),
            debug: false,
        }
        .message()
    };
    assert_eq!(
        message(Notice::LeakDetected, Some("under_reservoir")),
        "Flood under the barrel at the aquarium."
    );
    assert_eq!(
        message(Notice::LeakDetected, Some("under_sump")),
        "Flood under the sump at the aquarium."
    );
    assert_eq!(
        message(Notice::LeakDetected, None),
        "Leak detected at the aquarium."
    );
    assert_eq!(
        message(Notice::LeakCleared, Some("under_reservoir")),
        "The floor under the barrel is dry again."
    );
    assert_eq!(
        message(Notice::LeakCleared, Some("under_sump")),
        "The floor under the sump is dry again."
    );
    assert_eq!(
        message(Notice::LeakCleared, None),
        "The aquarium leak alarm has cleared."
    );
    assert_eq!(Notice::LeakDetected.title(), "leak detected");
    assert_eq!(Notice::LeakCleared.title(), "leak cleared");
}

#[test]
fn alerts_from_notices_and_faults_are_not_debug() {
    assert!(!Alert::from(Notice::LeakDetected).debug);
    let fault = Fault {
        notice: Notice::HeaterSensorFault,
        subject: Subject::new("tank"),
    };
    assert!(!Alert::from(fault).debug);
}

#[test]
fn float_notices_keep_their_wire_names_and_topic() {
    for (notice, wire) in [
        (Notice::FloatTripped, "float_tripped"),
        (Notice::FloatsPowerSuspect, "floats_power_suspect"),
        (Notice::FloatsUnavailable, "floats_unavailable"),
        (Notice::FloatSensorMismatch, "float_sensor_mismatch"),
    ] {
        assert_eq!(serde_json::to_value(notice).unwrap(), wire);
        assert_eq!(notice.topic(), Topic::Water);
    }
}

#[test]
fn lockout_notices_keep_their_wire_names_and_topic() {
    for (notice, wire) in [
        (Notice::FloodLockout, "flood_lockout"),
        (Notice::FloodLockoutReleased, "flood_lockout_released"),
    ] {
        assert_eq!(serde_json::to_value(notice).unwrap(), wire);
        assert_eq!(notice.topic(), Topic::Leak);
        assert!(!notice.waits_to_be_sure());
    }
    assert_eq!(Notice::FloodLockout.title(), "pumps locked out");
    assert_eq!(
        Notice::FloodLockoutReleased.title(),
        "pump lockout released"
    );
    assert_eq!(
        Alert::from(Notice::FloodLockout).message(),
        "Pumps locked out after a flood: check the floor, then release the lockout on the dashboard."
    );
    assert_eq!(
        Alert::from(Notice::FloodLockoutReleased).message(),
        "The pump lockout after the flood has been released."
    );
}

#[test]
fn a_resumed_outage_is_not_told_again_and_ends_on_steady_telemetry() {
    let start = Instant::now();
    let mut monitor = Monitor::default();
    monitor.resume();
    let mut notices = Vec::new();
    for (at, reading) in [
        (0, EMPTY),
        (30, fresh(1)),
        (60, fresh(2)),
        (90, fresh(3)),
        (120, fresh(4)),
        (150, fresh(5)),
    ] {
        let (next, notice) = monitor.observe(reading, start + Duration::from_secs(at), LIMITS);
        monitor = next;
        notices.extend(notice.map(|notice| (at, notice)));
    }
    assert_eq!(notices, [(150, Notice::TelemetryRestored)]);
}

#[test]
fn restarts_have_their_own_topic() {
    assert_eq!(Notice::ControllerRestarted.topic(), Topic::Restarts);
    assert_eq!(Topic::Restarts.as_str(), "restarts");
    assert!(Topic::ALL.contains(&Topic::Restarts));
}

#[test]
fn restart_sentences_name_the_cause() {
    let message = |cause: &str| {
        Alert {
            notice: Notice::ControllerRestarted,
            celsius: None,
            subject: Subject::new(cause),
            debug: false,
        }
        .message()
    };
    assert_eq!(
        message("task_watchdog:sump_light"),
        "The controller restarted: the sump light loop stopped responding."
    );
    assert_eq!(
        message("task_watchdog:co2"),
        "The controller restarted: the CO2 loop stopped responding."
    );
    assert_eq!(
        message("task_watchdog:levels"),
        "The controller restarted: the water level loop stopped responding."
    );
    assert_eq!(
        message("task_watchdog:main"),
        "The controller restarted: the main task stopped responding."
    );
    assert_eq!(
        message("task_watchdog"),
        "The controller restarted: the watchdog thread stopped responding."
    );
    assert_eq!(
        message("interrupt_watchdog"),
        "The controller restarted: a hardware watchdog fired."
    );
    assert_eq!(
        message("other_watchdog"),
        "The controller restarted: a hardware watchdog fired."
    );
    assert_eq!(
        message("panic"),
        "The controller restarted after a firmware panic."
    );
    assert_eq!(
        message("brownout"),
        "The controller restarted after a supply voltage drop."
    );
}

#[test]
fn only_unexpected_boots_raise_an_alert() {
    let boot = |unexpected| Boot {
        id: 1,
        unexpected,
        cause: Subject::new("panic"),
        debug: true,
    };
    let alert = boot(true).alert().unwrap();
    assert_eq!(alert.notice, Notice::ControllerRestarted);
    assert_eq!(alert.subject, Subject::new("panic"));
    assert!(alert.debug);
    assert_eq!(boot(false).alert(), None);
    assert_eq!(Occurrence::Booted(boot(true)).raised(), Some(alert));
    assert_eq!(Occurrence::Booted(boot(false)).raised(), None);
}
