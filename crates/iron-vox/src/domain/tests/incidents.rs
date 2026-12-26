use std::time::{Duration, Instant};

use super::*;

fn key(kind: IncidentKind, subject: &str) -> IncidentKey {
    IncidentKey {
        kind,
        subject: Subject::new(subject),
    }
}

#[test]
fn openers_open_an_incident_keyed_by_their_subject() {
    assert_eq!(
        Notice::FloatTripped.effect(Subject::new("sump_max")),
        Effect::Open(key(IncidentKind::FloatTripped, "sump_max"))
    );
    assert_eq!(
        Notice::TelemetryMissing.effect(None),
        Effect::Open(IncidentKey::plain(IncidentKind::TelemetryMissing))
    );
    assert_eq!(
        Notice::PhLatched.effect(None),
        Effect::Open(IncidentKey::plain(IncidentKind::PhLatched))
    );
    assert_eq!(
        Notice::DebugEntered.effect(None),
        Effect::Open(IncidentKey::plain(IncidentKind::Debug))
    );
    assert_eq!(
        Notice::FloodLockout.effect(None),
        Effect::Open(IncidentKey::plain(IncidentKind::FloodLockout))
    );
}

#[test]
fn clearing_notices_close_and_reminders_attach() {
    assert_eq!(
        Notice::TemperatureNormal.effect(None),
        Effect::Close(&[IncidentKind::TemperatureHigh, IncidentKind::TemperatureLow])
    );
    assert_eq!(
        Notice::TelemetryRestored.effect(None),
        Effect::Close(&[IncidentKind::TelemetryMissing])
    );
    assert_eq!(
        Notice::LeakCleared.effect(Subject::new("under_reservoir")),
        Effect::End(key(IncidentKind::Leak, "under_reservoir"))
    );
    assert_eq!(
        Notice::LeakCleared.effect(None),
        Effect::End(IncidentKey::plain(IncidentKind::Leak))
    );
    assert_eq!(
        Notice::DebugLeft.effect(None),
        Effect::Close(&[IncidentKind::Debug])
    );
    assert_eq!(
        Notice::FloodLockoutReleased.effect(None),
        Effect::Close(&[IncidentKind::FloodLockout])
    );
    assert_eq!(
        Notice::DebugReminder.effect(Subject::new("120")),
        Effect::Attach(IncidentKind::Debug)
    );
    assert_eq!(
        Notice::HeaterRecovered.effect(Subject::new("tank")),
        Effect::None
    );
}

#[test]
fn severity_follows_the_toast_tones() {
    assert_eq!(IncidentKind::Leak.severity(), Severity::Critical);
    assert_eq!(IncidentKind::FloodLockout.severity(), Severity::Critical);
    assert_eq!(IncidentKind::FloatTripped.severity(), Severity::Critical);
    assert_eq!(IncidentKind::TelemetryMissing.severity(), Severity::Warning);
    assert_eq!(IncidentKind::StorageFault.severity(), Severity::Warning);
    assert_eq!(
        IncidentKind::HeaterSensorFault.severity(),
        Severity::Warning
    );
    assert_eq!(
        IncidentKind::TemperatureProbeLost.severity(),
        Severity::Warning
    );
    assert_eq!(IncidentKind::Debug.severity(), Severity::Info);
}

#[test]
fn a_lost_temperature_probe_opens_its_own_incident() {
    assert_eq!(
        Notice::TemperatureProbeLost.effect(Subject::new("tank")),
        Effect::Open(key(IncidentKind::TemperatureProbeLost, "tank"))
    );
    assert_eq!(
        IncidentKind::TemperatureProbeLost.as_str(),
        "temperature_probe_lost"
    );
    assert_eq!(Notice::TemperatureProbeLost.topic(), Topic::Temperature);
    assert!(Notice::TemperatureProbeLost.waits_to_be_sure());
    assert_eq!(
        Notice::TemperatureProbeLost.title(),
        "temperature probe not responding"
    );
}

#[test]
fn faults_map_back_to_their_notice() {
    let fault = Fault {
        notice: Notice::BarrelFault,
        subject: Subject::new("overtime"),
    };
    let key = IncidentKey::of(fault).unwrap();
    assert_eq!(key.kind, IncidentKind::BarrelFault);
    assert_eq!(key.kind.fault_notice(), Some(Notice::BarrelFault));
    assert_eq!(IncidentKind::Leak.fault_notice(), None);
    assert_eq!(IncidentKind::FloodLockout.fault_notice(), None);
}

#[test]
fn only_temperature_incidents_track_a_peak() {
    assert!(IncidentKind::TemperatureHigh.tracks_peak());
    assert!(IncidentKind::TemperatureLow.tracks_peak());
    assert!(!IncidentKind::Leak.tracks_peak());
}

#[test]
fn every_fault_kind_round_trips_through_its_notice() {
    let kinds = [
        IncidentKind::HeaterProbeDivergence,
        IncidentKind::HeaterSensorFault,
        IncidentKind::HeaterOverTemperature,
        IncidentKind::HeaterOutputFault,
        IncidentKind::CirculationStarved,
        IncidentKind::ReturnHeld,
        IncidentKind::LevelSensorsSuspect,
        IncidentKind::ExpanderUnavailable,
        IncidentKind::FloatTripped,
        IncidentKind::FloatsPowerSuspect,
        IncidentKind::FloatsUnavailable,
        IncidentKind::FloatSensorMismatch,
        IncidentKind::BarrelFault,
        IncidentKind::Co2ValveFault,
        IncidentKind::StorageFault,
        IncidentKind::TemperatureProbeLost,
    ];
    for kind in kinds {
        let notice = kind.fault_notice().unwrap();
        assert_eq!(IncidentKind::opened_by(notice), Some(kind));
    }
}

const LIMITS: AlarmLimits = AlarmLimits {
    min_c: 24.0,
    max_c: 29.0,
    alert_after: Duration::from_secs(60),
    recovery_after: Duration::from_secs(120),
    stall_after: Duration::from_secs(60),
    remind_every: None,
};

const CALM: Vitals = Vitals {
    flood: DRY,
    tank_c: Some(26.5),
    sump_c: Some(26.4),
    ph_latched: false,
    faults: Vec::new(),
    debug: false,
};

fn run(mut alarms: Alarms, script: &[(u64, Vitals)]) -> Vec<(u64, Occurrence)> {
    let start = Instant::now();
    let mut seen = Vec::new();
    for (step, (from, vitals)) in script.iter().enumerate() {
        let until = script.get(step + 1).map_or(from + 1, |next| next.0);
        for at in (*from..until).step_by(10) {
            let (next, occurrences) =
                alarms.observe(at + 1, vitals, start + Duration::from_secs(at), LIMITS);
            alarms = next;
            seen.extend(occurrences.into_iter().map(|occurrence| (at, occurrence)));
        }
    }
    seen
}

fn ended(seen: &[(u64, Occurrence)]) -> Vec<(u64, IncidentKey)> {
    seen.iter()
        .filter_map(|(at, occurrence)| match occurrence {
            Occurrence::Ended(key) => Some((*at, *key)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_cleared_fault_ends_its_incident_without_a_notice() {
    let starved = Vitals {
        faults: vec![Fault {
            notice: Notice::CirculationStarved,
            subject: None,
        }],
        ..CALM
    };
    let seen = run(Alarms::default(), &[(0, starved), (300, CALM), (500, CALM)]);
    assert_eq!(
        ended(&seen),
        [(420, IncidentKey::plain(IncidentKind::CirculationStarved))]
    );
    let raised: Vec<Notice> = seen
        .iter()
        .filter_map(|(_, o)| o.raised())
        .map(|alert| alert.notice)
        .collect();
    assert_eq!(raised, [Notice::CirculationStarved]);
}

#[test]
fn a_recovered_heater_ends_its_incident_and_still_tells_about_it() {
    let broken = Vitals {
        faults: vec![Fault {
            notice: Notice::HeaterSensorFault,
            subject: Subject::new("sump"),
        }],
        ..CALM
    };
    let seen = run(Alarms::default(), &[(0, broken), (300, CALM), (500, CALM)]);
    assert_eq!(
        ended(&seen),
        [(420, key(IncidentKind::HeaterSensorFault, "sump"))]
    );
    assert!(
        seen.iter()
            .any(|(at, o)| *at == 420
                && o.raised().map(|a| a.notice) == Some(Notice::HeaterRecovered))
    );
}

#[test]
fn a_released_ph_latch_ends_its_incident() {
    let latched = Vitals {
        ph_latched: true,
        ..CALM
    };
    let seen = run(Alarms::default(), &[(0, latched), (30, CALM)]);
    assert_eq!(
        ended(&seen),
        [(30, IncidentKey::plain(IncidentKind::PhLatched))]
    );
}

#[test]
fn a_warmer_reading_moves_the_peak_in_steps_of_a_tenth() {
    let at = |tank_c| Vitals {
        tank_c: Some(tank_c),
        ..CALM
    };
    let seen = run(
        Alarms::default(),
        &[
            (0, at(30.0)),
            (100, at(30.05)),
            (200, at(30.3)),
            (300, at(30.1)),
        ],
    );
    let peaks: Vec<(u64, f32)> = seen
        .iter()
        .filter_map(|(at, o)| match o {
            Occurrence::Peak(key, celsius) => {
                assert_eq!(*key, IncidentKey::plain(IncidentKind::TemperatureHigh));
                Some((*at, *celsius))
            }
            _ => None,
        })
        .collect();
    assert_eq!(peaks, [(200, 30.3)]);
    let high = seen
        .iter()
        .find_map(|(_, o)| o.raised().filter(|a| a.notice == Notice::TemperatureHigh))
        .unwrap();
    assert_eq!(high.celsius, Some(30.0));
}

fn peaks(seen: &[(u64, Occurrence)], kind: IncidentKind) -> Vec<(u64, f32)> {
    seen.iter()
        .filter_map(|(at, o)| match o {
            Occurrence::Peak(key, celsius) if *key == IncidentKey::plain(kind) => {
                Some((*at, *celsius))
            }
            _ => None,
        })
        .collect()
}

fn tank(tank_c: f32) -> Vitals {
    Vitals {
        tank_c: Some(tank_c),
        ..CALM
    }
}

#[test]
fn a_peak_step_of_exactly_a_tenth_is_not_lost_to_rounding() {
    let seen = run(
        Alarms::default(),
        &[(0, tank(30.2)), (100, tank(30.3)), (200, tank(30.3))],
    );
    assert_eq!(peaks(&seen, IncidentKind::TemperatureHigh), [(100, 30.3)]);
}

#[test]
fn a_colder_reading_moves_the_low_peak_in_steps_of_a_tenth() {
    let seen = run(
        Alarms::default(),
        &[
            (0, tank(23.0)),
            (100, tank(22.8)),
            (200, tank(22.75)),
            (300, tank(22.8)),
        ],
    );
    assert_eq!(peaks(&seen, IncidentKind::TemperatureLow), [(100, 22.8)]);
}

#[test]
fn a_missing_reading_does_not_restart_the_peak() {
    let silent = Vitals {
        tank_c: None,
        ..CALM
    };
    let seen = run(
        Alarms::default(),
        &[(0, tank(30.0)), (100, silent), (110, tank(30.0))],
    );
    assert_eq!(peaks(&seen, IncidentKind::TemperatureHigh), []);
}

#[test]
fn a_second_probe_in_the_band_raises_the_peak_without_a_second_alert() {
    let both = |sump_c| Vitals {
        sump_c: Some(sump_c),
        ..tank(30.0)
    };
    let seen = run(
        Alarms::default(),
        &[(0, tank(30.0)), (100, both(30.4)), (200, both(30.4))],
    );
    let highs = seen
        .iter()
        .filter_map(|(_, o)| o.raised())
        .filter(|alert| alert.notice == Notice::TemperatureHigh)
        .count();
    assert_eq!(highs, 1);
    assert_eq!(peaks(&seen, IncidentKind::TemperatureHigh), [(160, 30.4)]);
}

#[test]
fn a_fault_that_clears_before_it_is_told_leaves_no_trace() {
    let starved = Vitals {
        faults: vec![Fault {
            notice: Notice::CirculationStarved,
            subject: None,
        }],
        ..CALM
    };
    let seen = run(Alarms::default(), &[(0, starved), (30, CALM), (300, CALM)]);
    assert!(seen.is_empty());
}

fn resumed(open: &[OpenIncident], limits: AlarmLimits) -> Alarms {
    let mut alarms = Alarms::default();
    alarms.resume(open, Instant::now(), limits);
    alarms
}

fn open(key: IncidentKey) -> OpenIncident {
    OpenIncident {
        key,
        elapsed: Duration::from_secs(600),
        peak: None,
    }
}

fn raised_named(seen: &[(u64, Occurrence)]) -> Vec<(u64, Notice, Option<Subject>)> {
    seen.iter()
        .filter_map(|(at, o)| o.raised().map(|a| (*at, a.notice, a.subject)))
        .collect()
}

#[test]
fn a_resumed_leak_is_not_told_again_and_clears_when_dry() {
    let alarms = resumed(&[open(IncidentKey::plain(IncidentKind::Leak))], LIMITS);
    let wet = Vitals {
        flood: Flood {
            unlocated: true,
            ..DRY
        },
        ..CALM
    };
    let seen = run(alarms, &[(0, wet), (30, CALM), (200, CALM)]);
    assert_eq!(raised_named(&seen), [(150, Notice::LeakCleared, None)]);
}

#[test]
fn a_resumed_sump_leak_stays_quiet_while_wet_and_clears_after_staying_dry() {
    let sump = key(IncidentKind::Leak, "under_sump");
    let alarms = resumed(&[open(sump)], LIMITS);
    let wet = Vitals {
        flood: Flood {
            under_sump: true,
            ..DRY
        },
        ..CALM
    };
    let seen = run(alarms, &[(0, wet), (30, CALM), (200, CALM)]);
    assert_eq!(
        raised_named(&seen),
        [(150, Notice::LeakCleared, Subject::new("under_sump"))]
    );
}

#[test]
fn a_resumed_leak_without_a_probe_clears_once_the_probes_read_dry() {
    let alarms = resumed(&[open(IncidentKey::plain(IncidentKind::Leak))], LIMITS);
    let seen = run(alarms, &[(0, CALM), (200, CALM)]);
    assert_eq!(raised_named(&seen), [(120, Notice::LeakCleared, None)]);
}

#[test]
fn a_resumed_leak_with_an_unknown_subject_is_unlocated() {
    let alarms = resumed(&[open(key(IncidentKind::Leak, "something"))], LIMITS);
    let wet = Vitals {
        flood: Flood {
            unlocated: true,
            ..DRY
        },
        ..CALM
    };
    let seen = run(alarms, &[(0, wet), (30, CALM), (200, CALM)]);
    assert_eq!(raised_named(&seen), [(150, Notice::LeakCleared, None)]);
}

#[test]
fn a_resumed_lockout_stays_quiet_while_latched_and_is_released_once() {
    let alarms = resumed(
        &[open(IncidentKey::plain(IncidentKind::FloodLockout))],
        LIMITS,
    );
    let latched = Vitals {
        flood: Flood {
            latched: true,
            ..DRY
        },
        ..CALM
    };
    let seen = run(alarms, &[(0, latched), (100, CALM), (200, CALM)]);
    assert_eq!(
        raised_named(&seen),
        [(100, Notice::FloodLockoutReleased, None)]
    );
}

#[test]
fn a_resumed_fault_ends_when_gone_and_stays_quiet_while_present() {
    let fault = Fault {
        notice: Notice::FloatTripped,
        subject: Subject::new("sump_max"),
    };
    let key = IncidentKey::of(fault).unwrap();
    let present = Vitals {
        faults: vec![fault],
        ..CALM
    };
    let quiet = run(resumed(&[open(key)], LIMITS), &[(0, present), (300, CALM)]);
    assert!(quiet.iter().all(|(at, _)| *at >= 300));
    let gone = run(resumed(&[open(key)], LIMITS), &[(0, CALM), (200, CALM)]);
    assert_eq!(ended(&gone), [(120, key)]);
    assert!(gone.iter().all(|(_, o)| o.raised().is_none()));
}

#[test]
fn a_resumed_heat_wave_keeps_its_peak_and_closes_when_normal() {
    let wave = OpenIncident {
        peak: Some(30.5),
        ..open(IncidentKey::plain(IncidentKind::TemperatureHigh))
    };
    let warm = Vitals {
        tank_c: Some(30.0),
        ..CALM
    };
    let seen = run(
        resumed(&[wave], LIMITS),
        &[(0, warm), (100, CALM), (300, CALM)],
    );
    let notices: Vec<(u64, Notice)> = seen
        .iter()
        .filter_map(|(at, o)| o.raised().map(|a| (*at, a.notice)))
        .collect();
    assert_eq!(notices, [(220, Notice::TemperatureNormal)]);
    assert!(seen.iter().all(|(_, o)| !matches!(o, Occurrence::Peak(..))));
}

#[test]
fn a_resumed_debug_session_reminds_on_its_original_schedule() {
    let limits = AlarmLimits {
        remind_every: Some(Duration::from_secs(7200)),
        ..LIMITS
    };
    let session = OpenIncident {
        elapsed: Duration::from_secs(3 * 3600),
        ..open(IncidentKey::plain(IncidentKind::Debug))
    };
    let debug = Vitals {
        debug: true,
        ..CALM
    };
    let mut alarms = resumed(&[session], limits);
    let start = Instant::now();
    let mut reminders = Vec::new();
    for at in (0..=3600).step_by(600) {
        let (next, seen) = alarms.observe(at + 1, &debug, start + Duration::from_secs(at), limits);
        alarms = next;
        reminders.extend(
            seen.into_iter()
                .filter_map(Occurrence::raised)
                .map(|alert| (at, alert.notice)),
        );
    }
    assert_eq!(reminders, [(3600, Notice::DebugReminder)]);
}

#[test]
fn resumed_high_and_low_waves_are_both_kept_quiet() {
    let high = OpenIncident {
        peak: Some(30.5),
        ..open(IncidentKey::plain(IncidentKind::TemperatureHigh))
    };
    let low = OpenIncident {
        peak: Some(23.0),
        ..open(IncidentKey::plain(IncidentKind::TemperatureLow))
    };
    let split = Vitals {
        tank_c: Some(30.0),
        sump_c: Some(23.2),
        ..CALM
    };
    let seen = run(resumed(&[high, low], LIMITS), &[(0, split), (300, CALM)]);
    assert!(seen
        .iter()
        .filter(|(at, _)| *at < 300)
        .all(|(_, o)| o.raised().is_none() && !matches!(o, Occurrence::Peak(..))));
}

#[test]
fn a_resumed_wave_waits_for_a_reading_before_applying_and_keeps_its_peak() {
    let wave = OpenIncident {
        peak: Some(30.5),
        ..open(IncidentKey::plain(IncidentKind::TemperatureHigh))
    };
    let silent = Vitals {
        tank_c: None,
        sump_c: None,
        ..CALM
    };
    let seen = run(
        resumed(&[wave], LIMITS),
        &[(0, silent), (30, tank(30.0)), (200, tank(30.0))],
    );
    assert!(seen.iter().all(|(_, o)| !matches!(o, Occurrence::Peak(..))));
    assert!(seen.iter().all(|(_, o)| o.raised().is_none()));
}

#[test]
fn a_resumed_ph_latch_released_at_once_ends_without_a_notice() {
    let seen = run(
        resumed(&[open(IncidentKey::plain(IncidentKind::PhLatched))], LIMITS),
        &[(0, CALM), (30, CALM)],
    );
    assert_eq!(
        ended(&seen),
        [(0, IncidentKey::plain(IncidentKind::PhLatched))]
    );
    assert!(seen.iter().all(|(_, o)| o.raised().is_none()));
}

#[test]
fn a_resumed_heater_fault_that_is_gone_ends_and_tells_about_recovery() {
    let fault = Fault {
        notice: Notice::HeaterSensorFault,
        subject: Subject::new("tank"),
    };
    let key = IncidentKey::of(fault).unwrap();
    let seen = run(resumed(&[open(key)], LIMITS), &[(0, CALM), (200, CALM)]);
    assert_eq!(ended(&seen), [(120, key)]);
    let raised: Vec<(u64, Notice)> = seen
        .iter()
        .filter_map(|(at, o)| o.raised().map(|a| (*at, a.notice)))
        .collect();
    assert_eq!(raised, [(120, Notice::HeaterRecovered)]);
}

#[test]
fn a_resumed_debug_session_that_is_over_is_left_at_once() {
    let session = open(IncidentKey::plain(IncidentKind::Debug));
    let seen = run(resumed(&[session], LIMITS), &[(0, CALM), (30, CALM)]);
    let raised: Vec<(u64, Notice)> = seen
        .iter()
        .filter_map(|(at, o)| o.raised().map(|a| (*at, a.notice)))
        .collect();
    assert_eq!(raised, [(0, Notice::DebugLeft)]);
}

#[test]
fn incident_kind_names_match_their_serialised_form() {
    let kinds = [
        IncidentKind::TelemetryMissing,
        IncidentKind::Leak,
        IncidentKind::FloodLockout,
        IncidentKind::TemperatureHigh,
        IncidentKind::TemperatureLow,
        IncidentKind::PhLatched,
        IncidentKind::HeaterProbeDivergence,
        IncidentKind::HeaterSensorFault,
        IncidentKind::HeaterOverTemperature,
        IncidentKind::HeaterOutputFault,
        IncidentKind::CirculationStarved,
        IncidentKind::ReturnHeld,
        IncidentKind::LevelSensorsSuspect,
        IncidentKind::ExpanderUnavailable,
        IncidentKind::FloatTripped,
        IncidentKind::FloatsPowerSuspect,
        IncidentKind::FloatsUnavailable,
        IncidentKind::FloatSensorMismatch,
        IncidentKind::BarrelFault,
        IncidentKind::Co2ValveFault,
        IncidentKind::StorageFault,
        IncidentKind::TemperatureProbeLost,
        IncidentKind::Debug,
        IncidentKind::ControllerRestarted,
    ];
    assert_eq!(kinds.len(), 24);
    for kind in kinds {
        assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
    }
}

#[test]
fn a_restart_is_a_momentary_incident() {
    assert_eq!(
        Notice::ControllerRestarted.effect(Subject::new("panic")),
        Effect::Momentary(key(IncidentKind::ControllerRestarted, "panic"))
    );
    assert_eq!(
        IncidentKind::ControllerRestarted.severity(),
        Severity::Warning
    );
    assert_eq!(
        IncidentKind::ControllerRestarted.as_str(),
        "controller_restarted"
    );
    assert_eq!(IncidentKind::ControllerRestarted.fault_notice(), None);
}
