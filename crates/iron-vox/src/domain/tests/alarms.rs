use std::time::{Duration, Instant};

use super::*;

const LIMITS: AlarmLimits = AlarmLimits {
    min_c: 24.0,
    max_c: 29.0,
    alert_after: Duration::from_secs(60),
    recovery_after: Duration::from_secs(120),
};

const CALM: Vitals = Vitals {
    leak: false,
    tank_c: Some(26.5),
    sump_c: Some(26.4),
    ph_latched: false,
};

fn at_tank(tank_c: f32) -> Option<Vitals> {
    Some(Vitals {
        tank_c: Some(tank_c),
        ..CALM
    })
}

fn replay(readings: &[(u64, Option<Vitals>)]) -> Vec<(u64, Notice)> {
    let start = Instant::now();
    let mut alarms = Alarms::default();
    let mut raised = Vec::new();
    for &(at, vitals) in readings {
        match vitals {
            Some(vitals) => {
                let (next, alerts) =
                    alarms.observe(vitals, start + Duration::from_secs(at), LIMITS);
                alarms = next;
                raised.extend(alerts.into_iter().map(|alert| (at, alert.notice)));
            }
            None => alarms = alarms.interrupted(),
        }
    }
    raised
}

#[test]
fn a_leak_alerts_at_once_and_clears_only_after_staying_dry() {
    let wet = Some(Vitals { leak: true, ..CALM });
    let dry = Some(CALM);
    assert_eq!(
        replay(&[
            (0, wet),
            (10, wet),
            (20, dry),
            (130, wet),
            (140, dry),
            (259, dry),
            (260, dry)
        ]),
        [(0, Notice::LeakDetected), (260, Notice::LeakCleared)]
    );
}

#[test]
fn a_short_temperature_spike_is_ignored() {
    assert_eq!(
        replay(&[
            (0, at_tank(30.0)),
            (50, at_tank(26.0)),
            (70, at_tank(30.0)),
            (120, at_tank(30.0))
        ]),
        []
    );
}

#[test]
fn sustained_heat_alerts_once_and_recovery_needs_a_margin() {
    assert_eq!(
        replay(&[
            (0, at_tank(29.5)),
            (60, at_tank(29.5)),
            (70, at_tank(28.9)),
            (300, at_tank(28.9)),
            (310, at_tank(28.5)),
            (430, at_tank(28.5)),
        ]),
        [
            (60, Notice::TemperatureHigh),
            (430, Notice::TemperatureNormal)
        ]
    );
}

#[test]
fn a_cold_sump_alerts_even_when_the_tank_is_fine() {
    let cold = Some(Vitals {
        sump_c: Some(22.0),
        ..CALM
    });
    assert_eq!(
        replay(&[(0, cold), (60, cold)]),
        [(60, Notice::TemperatureLow)]
    );
}

#[test]
fn losing_the_probe_that_alerted_is_not_a_recovery() {
    let blind = Some(Vitals {
        tank_c: None,
        ..CALM
    });
    assert_eq!(
        replay(&[
            (0, at_tank(30.0)),
            (60, at_tank(30.0)),
            (70, blind),
            (600, blind)
        ]),
        [(60, Notice::TemperatureHigh)]
    );
}

#[test]
fn a_failed_reading_restarts_the_wait() {
    assert_eq!(
        replay(&[
            (0, at_tank(30.0)),
            (30, None),
            (60, at_tank(30.0)),
            (119, at_tank(30.0))
        ]),
        []
    );
}

#[test]
fn every_new_ph_latch_alerts_once() {
    let latched = Some(Vitals {
        ph_latched: true,
        ..CALM
    });
    assert_eq!(
        replay(&[(0, latched), (10, latched), (20, Some(CALM)), (30, latched)]),
        [(0, Notice::PhLatched), (30, Notice::PhLatched)]
    );
}

#[test]
fn temperature_alerts_carry_the_offending_value() {
    let start = Instant::now();
    let (alarms, _) = Alarms::default().observe(at_tank(30.4).unwrap(), start, LIMITS);
    let (_, alerts) = alarms.observe(
        at_tank(30.4).unwrap(),
        start + Duration::from_secs(60),
        LIMITS,
    );
    assert_eq!(alerts[0].message(), "Aquarium water is too warm: 30.4 C.");
}
