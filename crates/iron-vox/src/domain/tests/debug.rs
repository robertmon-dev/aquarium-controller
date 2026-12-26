use std::time::{Duration, Instant};

use super::*;

const HOUR: Duration = Duration::from_secs(3600);

const LIMITS: AlarmLimits = AlarmLimits {
    min_c: 24.0,
    max_c: 29.0,
    alert_after: Duration::from_secs(60),
    recovery_after: Duration::from_secs(120),
    stall_after: Duration::from_secs(60),
    remind_every: Some(Duration::from_secs(2 * 3600)),
};

fn vitals(debug: bool, faults: Vec<Fault>) -> Vitals {
    Vitals {
        flood: Flood::default(),
        tank_c: Some(26.5),
        sump_c: Some(26.4),
        ph_latched: false,
        faults,
        debug,
    }
}

fn heater_fault() -> Fault {
    Fault {
        notice: Notice::HeaterSensorFault,
        subject: Subject::new("tank"),
    }
}

struct Run {
    alarms: Alarms,
    start: Instant,
    sample: u64,
}

impl Run {
    fn new() -> Self {
        Self {
            alarms: Alarms::default(),
            start: Instant::now(),
            sample: 0,
        }
    }

    fn at(&mut self, offset: Duration, vitals: &Vitals, limits: AlarmLimits) -> Vec<Alert> {
        self.sample += 1;
        let (next, alerts) = std::mem::take(&mut self.alarms).observe(
            self.sample,
            vitals,
            self.start + offset,
            limits,
        );
        self.alarms = next;
        alerts.into_iter().filter_map(Occurrence::raised).collect()
    }

    fn every_10s(&mut self, from: Duration, until: Duration, vitals: &Vitals) -> Vec<Alert> {
        let mut alerts = Vec::new();
        let mut at = from;
        while at < until {
            alerts.extend(self.at(at, vitals, LIMITS));
            at += Duration::from_secs(10);
        }
        alerts
    }
}

fn notices(alerts: &[Alert]) -> Vec<Notice> {
    alerts.iter().map(|alert| alert.notice).collect()
}

#[test]
fn entering_and_leaving_debug_alert_once_each() {
    let mut run = Run::new();
    assert!(run
        .at(Duration::ZERO, &vitals(false, vec![]), LIMITS)
        .is_empty());

    let entered = run.at(Duration::from_secs(10), &vitals(true, vec![]), LIMITS);
    assert_eq!(notices(&entered), [Notice::DebugEntered]);
    assert!(entered[0].debug);
    assert!(run
        .at(Duration::from_secs(20), &vitals(true, vec![]), LIMITS)
        .is_empty());

    let left = run.at(Duration::from_secs(30), &vitals(false, vec![]), LIMITS);
    assert_eq!(notices(&left), [Notice::DebugLeft]);
    assert!(!left[0].debug);
}

#[test]
fn a_reminder_comes_every_period_with_the_minutes_so_far() {
    let mut run = Run::new();
    let debug = vitals(true, vec![]);
    let alerts = run.every_10s(Duration::ZERO, 5 * HOUR, &debug);
    let reminders: Vec<&Alert> = alerts
        .iter()
        .filter(|alert| alert.notice == Notice::DebugReminder)
        .collect();
    assert_eq!(reminders.len(), 2);
    assert_eq!(reminders[0].subject, Subject::new("120"));
    assert_eq!(reminders[1].subject, Subject::new("240"));
    assert!(reminders.iter().all(|alert| alert.debug));
}

#[test]
fn reminders_can_be_switched_off() {
    let mut run = Run::new();
    let quiet = AlarmLimits {
        remind_every: None,
        ..LIMITS
    };
    run.at(Duration::ZERO, &vitals(true, vec![]), quiet);
    assert!(run.at(10 * HOUR, &vitals(true, vec![]), quiet).is_empty());
}

#[test]
fn a_long_gap_brings_one_reminder_not_a_burst() {
    let mut run = Run::new();
    run.at(Duration::ZERO, &vitals(true, vec![]), LIMITS);
    let after_gap = run.at(7 * HOUR, &vitals(true, vec![]), LIMITS);
    assert_eq!(notices(&after_gap), [Notice::DebugReminder]);
    assert_eq!(after_gap[0].subject, Subject::new("420"));
    assert!(run
        .at(
            7 * HOUR + Duration::from_secs(10),
            &vitals(true, vec![]),
            LIMITS
        )
        .is_empty());
    let next = run.at(8 * HOUR, &vitals(true, vec![]), LIMITS);
    assert_eq!(notices(&next), [Notice::DebugReminder]);
}

#[test]
fn alerts_raised_in_debug_are_marked_debug() {
    let mut run = Run::new();
    run.at(Duration::ZERO, &vitals(true, vec![]), LIMITS);
    let wet = Vitals {
        flood: Flood {
            under_sump: true,
            ..Flood::default()
        },
        ..vitals(true, vec![])
    };
    let leak = run.at(Duration::from_secs(10), &wet, LIMITS);
    assert_eq!(notices(&leak), [Notice::LeakDetected]);
    assert!(leak[0].debug);
}

fn latched(debug: bool, latched: bool) -> Vitals {
    Vitals {
        flood: Flood {
            latched,
            ..Flood::default()
        },
        ..vitals(debug, vec![])
    }
}

fn lockout_notices(alerts: &[Alert]) -> Vec<Notice> {
    notices(alerts)
        .into_iter()
        .filter(|notice| matches!(notice, Notice::FloodLockout | Notice::FloodLockoutReleased))
        .collect()
}

#[test]
fn debug_hides_the_lockout_without_releasing_it() {
    let mut run = Run::new();
    let told = run.at(Duration::ZERO, &latched(false, true), LIMITS);
    assert_eq!(lockout_notices(&told), [Notice::FloodLockout]);
    let in_debug = run.every_10s(
        Duration::from_secs(10),
        Duration::from_secs(100),
        &latched(true, false),
    );
    assert_eq!(lockout_notices(&in_debug), []);
    let back = run.every_10s(
        Duration::from_secs(100),
        Duration::from_secs(150),
        &latched(false, true),
    );
    assert_eq!(lockout_notices(&back), []);
    let released = run.every_10s(
        Duration::from_secs(150),
        Duration::from_secs(200),
        &latched(false, false),
    );
    assert_eq!(lockout_notices(&released), [Notice::FloodLockoutReleased]);
}

#[test]
fn a_resumed_lockout_stays_quiet_in_debug() {
    let start = Instant::now();
    let mut alarms = Alarms::default();
    alarms.resume(
        &[OpenIncident {
            key: IncidentKey::plain(IncidentKind::FloodLockout),
            elapsed: Duration::from_secs(600),
            peak: None,
        }],
        start,
        LIMITS,
    );
    let mut run = Run {
        alarms,
        start,
        sample: 0,
    };
    let in_debug = run.every_10s(
        Duration::ZERO,
        Duration::from_secs(100),
        &latched(true, false),
    );
    assert_eq!(lockout_notices(&in_debug), []);
}

#[test]
fn a_fault_told_before_debug_does_not_recover_while_in_debug() {
    let mut run = Run::new();
    let faulty = vitals(false, vec![heater_fault()]);
    let told = run.every_10s(Duration::ZERO, Duration::from_secs(120), &faulty);
    assert!(notices(&told).contains(&Notice::HeaterSensorFault));

    let in_debug = run.every_10s(
        Duration::from_secs(120),
        Duration::from_secs(1200),
        &vitals(true, vec![]),
    );
    assert_eq!(notices(&in_debug), [Notice::DebugEntered]);
}

#[test]
fn faults_are_not_raised_in_debug() {
    let mut run = Run::new();
    let alerts = run.every_10s(
        Duration::ZERO,
        Duration::from_secs(600),
        &vitals(true, vec![heater_fault()]),
    );
    assert_eq!(notices(&alerts), [Notice::DebugEntered]);
}

#[test]
fn faults_resume_after_leaving_debug() {
    let mut run = Run::new();
    run.every_10s(
        Duration::ZERO,
        Duration::from_secs(60),
        &vitals(true, vec![]),
    );
    let back = run.every_10s(
        Duration::from_secs(60),
        Duration::from_secs(300),
        &vitals(false, vec![heater_fault()]),
    );
    assert_eq!(notices(&back)[0], Notice::DebugLeft);
    assert!(notices(&back).contains(&Notice::HeaterSensorFault));
}

#[test]
fn a_zero_reminder_period_sends_no_reminders() {
    let mut run = Run::new();
    let zero = AlarmLimits {
        remind_every: Some(Duration::ZERO),
        ..LIMITS
    };
    let entered = run.at(Duration::ZERO, &vitals(true, vec![]), zero);
    assert_eq!(notices(&entered), [Notice::DebugEntered]);
    assert!(run.at(10 * HOUR, &vitals(true, vec![]), zero).is_empty());
}

#[test]
fn a_fault_gone_before_debug_waits_a_full_recovery_period_after_debug() {
    let mut run = Run::new();
    let calm = vitals(false, vec![]);
    let told = run.every_10s(
        Duration::ZERO,
        Duration::from_secs(120),
        &vitals(false, vec![heater_fault()]),
    );
    assert!(notices(&told).contains(&Notice::HeaterSensorFault));
    let gone = run.every_10s(Duration::from_secs(120), Duration::from_secs(180), &calm);
    assert!(gone.is_empty());

    let back_at = Duration::from_secs(180) + HOUR;
    let in_debug = run.every_10s(Duration::from_secs(180), back_at, &vitals(true, vec![]));
    assert_eq!(notices(&in_debug), [Notice::DebugEntered]);

    let left = run.at(back_at, &calm, LIMITS);
    assert_eq!(notices(&left), [Notice::DebugLeft]);
    let waiting = run.every_10s(
        back_at + Duration::from_secs(10),
        back_at + LIMITS.recovery_after,
        &calm,
    );
    assert!(waiting.is_empty());
    let recovered = run.at(back_at + LIMITS.recovery_after, &calm, LIMITS);
    assert_eq!(notices(&recovered), [Notice::HeaterRecovered]);
}
