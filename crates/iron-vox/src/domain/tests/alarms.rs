use std::time::{Duration, Instant};

use super::*;

const LIMITS: AlarmLimits = AlarmLimits {
    min_c: 24.0,
    max_c: 29.0,
    alert_after: Duration::from_secs(60),
    recovery_after: Duration::from_secs(120),
    stall_after: Duration::from_secs(60),
    remind_every: None,
};

const CALM: Vitals = Vitals {
    leak: false,
    tank_c: Some(26.5),
    sump_c: Some(26.4),
    ph_latched: false,
    faults: Vec::new(),
    debug: false,
};

fn at_tank(tank_c: f32) -> Option<Vitals> {
    Some(Vitals {
        tank_c: Some(tank_c),
        ..CALM
    })
}

fn replay(script: &[(u64, Option<Vitals>)]) -> Vec<(u64, Notice)> {
    let start = Instant::now();
    let mut alarms = Alarms::default();
    let mut raised = Vec::new();
    for (step, (from, vitals)) in script.iter().enumerate() {
        let from = *from;
        let until = script.get(step + 1).map_or(from + 1, |next| next.0);
        for at in (from..until).step_by(10) {
            let Some(vitals) = vitals else { continue };
            let now = start + Duration::from_secs(at);
            let (next, alerts) = alarms.observe(at, vitals, now, LIMITS);
            alarms = next;
            raised.extend(
                alerts
                    .into_iter()
                    .filter_map(Occurrence::raised)
                    .map(|alert| (at, alert.notice)),
            );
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
            (0, wet.clone()),
            (10, wet.clone()),
            (20, dry.clone()),
            (130, wet.clone()),
            (140, dry.clone()),
            (259, dry.clone()),
            (260, dry.clone())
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
        replay(&[(0, cold.clone()), (60, cold.clone())]),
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
            (70, blind.clone()),
            (600, blind.clone())
        ]),
        [(60, Notice::TemperatureHigh)]
    );
}

#[test]
fn a_long_silence_restarts_the_wait() {
    assert_eq!(
        replay(&[
            (0, at_tank(30.0)),
            (10, None),
            (80, at_tank(30.0)),
            (140, at_tank(30.0))
        ]),
        [(140, Notice::TemperatureHigh)]
    );
}

#[test]
fn two_hot_probes_raise_one_alert_and_one_all_clear() {
    let both = |tank_c, sump_c| {
        Some(Vitals {
            tank_c: Some(tank_c),
            sump_c: Some(sump_c),
            ..CALM
        })
    };
    assert_eq!(
        replay(&[
            (0, both(30.0, 26.0)),
            (30, both(30.0, 31.0)),
            (200, both(26.0, 31.0)),
            (400, both(26.0, 26.0)),
            (520, both(26.0, 26.0)),
        ]),
        [
            (60, Notice::TemperatureHigh),
            (520, Notice::TemperatureNormal)
        ]
    );
}

#[test]
fn every_new_ph_latch_alerts_once() {
    let latched = Some(Vitals {
        ph_latched: true,
        ..CALM
    });
    assert_eq!(
        replay(&[
            (0, latched.clone()),
            (10, latched.clone()),
            (20, Some(CALM)),
            (30, latched.clone())
        ]),
        [(0, Notice::PhLatched), (30, Notice::PhLatched)]
    );
}

#[test]
fn temperature_alerts_carry_the_offending_value() {
    let start = Instant::now();
    let (alarms, _) = Alarms::default().observe(0, &at_tank(30.4).unwrap(), start, LIMITS);
    let (_, alerts) = alarms.observe(
        60,
        &at_tank(30.4).unwrap(),
        start + Duration::from_secs(60),
        LIMITS,
    );
    let alerts: Vec<Alert> = alerts.into_iter().filter_map(Occurrence::raised).collect();
    assert_eq!(alerts[0].message(), "Aquarium water is too warm: 30.4 C.");
}

#[test]
fn a_probe_lost_while_hot_does_not_mute_the_other_one() {
    let tank_only = |tank_c| {
        Some(Vitals {
            tank_c: Some(tank_c),
            sump_c: None,
            ..CALM
        })
    };
    let both = Some(Vitals {
        tank_c: Some(26.0),
        sump_c: Some(30.0),
        ..CALM
    });
    assert_eq!(
        replay(&[
            (0, both.clone()),
            (60, both.clone()),
            (70, tank_only(26.0)),
            (900, tank_only(33.0)),
            (960, tank_only(33.0)),
        ]),
        [
            (60, Notice::TemperatureHigh),
            (960, Notice::TemperatureHigh)
        ]
    );
}
