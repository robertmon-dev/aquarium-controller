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

fn fault(notice: Notice, subject: &str) -> Fault {
    Fault {
        notice,
        subject: Subject::new(subject),
    }
}

fn replay(script: &[(u64, &[Fault])]) -> Vec<(u64, Notice, String)> {
    let start = Instant::now();
    let mut alarms = Alarms::default();
    let mut raised = Vec::new();
    for (step, &(from, faults)) in script.iter().enumerate() {
        let until = script.get(step + 1).map_or(from + 1, |next| next.0);
        for at in (from..until).step_by(10) {
            let vitals = Vitals {
                faults: faults.to_vec(),
                ..Vitals::default()
            };
            let now = start + Duration::from_secs(at);
            let (next, alerts) = alarms.observe(at, &vitals, now, LIMITS);
            alarms = next;
            raised.extend(
                alerts
                    .into_iter()
                    .filter_map(Occurrence::raised)
                    .map(|alert| {
                        let subject = alert.subject.map(|subject| subject.as_str().to_owned());
                        (at, alert.notice, subject.unwrap_or_default())
                    }),
            );
        }
    }
    raised
}

fn told(at: u64, notice: Notice, subject: &str) -> (u64, Notice, String) {
    (at, notice, subject.to_owned())
}

#[test]
fn a_lasting_heater_fault_is_told_once_and_so_is_its_end() {
    let broken = [fault(Notice::HeaterSensorFault, "sump")];
    assert_eq!(
        replay(&[(0, &broken), (300, &[]), (500, &[])]),
        [
            told(60, Notice::HeaterSensorFault, "sump"),
            told(420, Notice::HeaterRecovered, "sump"),
        ]
    );
}

#[test]
fn a_short_blip_is_not_told() {
    let broken = [fault(Notice::CirculationStarved, "")];
    assert_eq!(
        replay(&[(0, &broken), (50, &[]), (60, &broken), (110, &[])]),
        []
    );
}

#[test]
fn an_urgent_fault_is_told_at_once_and_again_only_after_it_was_gone() {
    let stopped = [fault(Notice::BarrelFault, "overtime")];
    assert_eq!(
        replay(&[
            (0, &stopped),
            (20, &[]),
            (60, &stopped),
            (80, &[]),
            (210, &stopped)
        ]),
        [
            told(0, Notice::BarrelFault, "overtime"),
            told(210, Notice::BarrelFault, "overtime"),
        ]
    );
}

#[test]
fn a_heater_is_not_working_again_while_another_of_its_faults_lasts() {
    let sensor = fault(Notice::HeaterSensorFault, "tank");
    let output = fault(Notice::HeaterOutputFault, "tank");
    let both = [sensor, output];
    let only_output = [output];
    assert_eq!(
        replay(&[(0, &both), (100, &only_output), (400, &[]), (600, &[])]),
        [
            told(60, Notice::HeaterSensorFault, "tank"),
            told(60, Notice::HeaterOutputFault, "tank"),
            told(520, Notice::HeaterRecovered, "tank"),
        ]
    );
}

#[test]
fn each_storage_record_is_told_once() {
    let first = fault(Notice::StorageFault, "heat_rec");
    let second = fault(Notice::StorageFault, "cal_rec");
    let one = [first];
    let two = [first, second];
    assert_eq!(
        replay(&[(0, &one), (100, &two), (600, &two)]),
        [
            told(0, Notice::StorageFault, "heat_rec"),
            told(100, Notice::StorageFault, "cal_rec"),
        ]
    );
}

#[test]
fn a_long_silence_restarts_the_wait_for_a_fault() {
    let start = Instant::now();
    let vitals = Vitals {
        faults: vec![fault(Notice::ExpanderUnavailable, "")],
        ..Vitals::default()
    };
    let mut alarms = Alarms::default();
    let mut told_at = Vec::new();
    for at in [0, 30, 200, 230, 260] {
        let (next, alerts) = alarms.observe(at, &vitals, start + Duration::from_secs(at), LIMITS);
        alarms = next;
        told_at.extend(alerts.iter().any(|o| o.raised().is_some()).then_some(at));
    }
    assert_eq!(told_at, [260]);
}

#[test]
fn messages_name_what_they_are_about() {
    let message = |notice, subject| {
        Alert {
            notice,
            celsius: None,
            subject: Subject::new(subject),
            debug: false,
        }
        .message()
    };
    assert_eq!(
        message(Notice::HeaterSensorFault, "sump"),
        "Sump heater stopped: its temperature probe is not reading."
    );
    assert_eq!(
        message(Notice::HeaterRecovered, ""),
        "Heaters are working again."
    );
    assert_eq!(
        message(Notice::TemperatureProbeLost, "tank"),
        "The tank temperature probe is not responding."
    );
    assert_eq!(
        message(Notice::TemperatureProbeLost, "sump"),
        "The sump temperature probe is not responding."
    );
    assert_eq!(
        message(Notice::TemperatureProbeLost, ""),
        "Neither temperature probe is responding (1-Wire bus)."
    );
    assert_eq!(
        message(Notice::StorageFault, "heat_rec"),
        "Controller storage record heat_rec cannot be used."
    );
    assert_eq!(
        message(Notice::BarrelFault, "overtime"),
        "Barrel filling stopped on a fault (overtime)."
    );
}

#[test]
fn a_subject_survives_the_queue_and_is_cut_to_its_size() {
    let subject = Subject::new("co2_settings").unwrap();
    let json = serde_json::to_string(&subject).unwrap();
    assert_eq!(json, "\"co2_settings\"");
    assert_eq!(serde_json::from_str::<Subject>(&json).unwrap(), subject);
    assert_eq!(Subject::new(&"x".repeat(80)).unwrap().as_str().len(), 31);
    assert_eq!(Subject::new(""), None);
}

#[test]
fn no_heater_is_working_again_while_a_divergence_holds_both_off() {
    let hot = [fault(Notice::HeaterOverTemperature, "tank")];
    let apart = [fault(Notice::HeaterProbeDivergence, "")];
    assert_eq!(
        replay(&[(0, &hot), (100, &apart), (500, &apart)]),
        [
            told(60, Notice::HeaterOverTemperature, "tank"),
            told(160, Notice::HeaterProbeDivergence, ""),
        ]
    );
}

#[test]
fn the_end_of_a_divergence_is_not_the_all_clear_while_a_heater_is_still_broken() {
    let both = [
        fault(Notice::HeaterProbeDivergence, ""),
        fault(Notice::HeaterOutputFault, "sump"),
    ];
    let output = [fault(Notice::HeaterOutputFault, "sump")];
    assert_eq!(
        replay(&[(0, &both), (100, &output), (400, &[]), (600, &[])]),
        [
            told(60, Notice::HeaterProbeDivergence, ""),
            told(60, Notice::HeaterOutputFault, "sump"),
            told(520, Notice::HeaterRecovered, "sump"),
        ]
    );
}

#[test]
fn unreadable_floats_wait_while_a_tripped_float_is_told_at_once() {
    let tripped = [fault(Notice::FloatTripped, "sump_min")];
    let unreadable = [fault(Notice::FloatsUnavailable, "")];
    assert_eq!(
        replay(&[(0, &tripped), (30, &unreadable), (200, &[])]),
        [
            told(0, Notice::FloatTripped, "sump_min"),
            told(90, Notice::FloatsUnavailable, ""),
        ]
    );
}

#[test]
fn float_messages_name_the_float_or_the_sensor() {
    let message = |notice, subject| {
        Alert {
            notice,
            celsius: None,
            subject: Subject::new(subject),
            debug: false,
        }
        .message()
    };
    assert_eq!(
        message(Notice::FloatTripped, "reservoir_min"),
        "The barrel minimum float switch tripped."
    );
    assert_eq!(
        message(Notice::FloatsPowerSuspect, ""),
        "All four float switches read tripped, their 24 V supply is probably off."
    );
    assert_eq!(
        message(Notice::FloatsUnavailable, ""),
        "The float switch expander is not responding, water changes are refused."
    );
    assert_eq!(
        message(Notice::FloatSensorMismatch, "sump_pump"),
        "Level sensor sump_pump contradicts its float switch."
    );
}
