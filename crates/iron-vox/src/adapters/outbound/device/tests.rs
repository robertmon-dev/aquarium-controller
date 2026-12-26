use serde_json::json;

use super::*;
use crate::domain::{Notice, Topic};

pub(super) fn payload(leak: bool, flood: Option<serde_json::Value>) -> String {
    let mut body = json!({
        "system_health": {"uptime_seconds": 42, "free_heap_kb": 100},
        "temperature": {"tank_celsius": 26.5, "sump_celsius": null, "sensors_healthy": false, "available": false},
        "co2": {"solenoid_open": false, "ph_latched": true},
        "leak_detected": leak,
    });
    if let Some(flood) = flood {
        body["flood"] = flood;
    }
    body.to_string()
}

#[test]
fn reads_vitals_and_keeps_the_snapshot_as_received() {
    let raw = payload(false, None);
    let snapshot = parse_snapshot(raw.clone()).unwrap();
    assert!(snapshot.reading.telemetry == Telemetry::Fresh { uptime_s: 42 });
    assert_eq!(
        snapshot.reading.vitals,
        Some(Vitals {
            flood: Flood::default(),
            tank_c: Some(26.5),
            sump_c: None,
            ph_latched: true,
            faults: Vec::new(),
            debug: false,
        })
    );
    assert_eq!(snapshot.payload, raw);
}

fn flood_of(leak: bool, flood: Option<serde_json::Value>) -> Flood {
    parse_snapshot(payload(leak, flood))
        .unwrap()
        .reading
        .vitals
        .unwrap()
        .flood
}

#[test]
fn a_wet_probe_names_where_the_water_is() {
    let probes = json!({"probes": {"reservoir": true, "sump": false}, "latched": false});
    assert_eq!(
        flood_of(true, Some(probes)),
        Flood {
            under_reservoir: true,
            ..Flood::default()
        }
    );
}

#[test]
fn a_leak_without_probe_readings_is_unlocated() {
    let unread = json!({"probes": null, "latched": false});
    for flood in [Some(unread), None] {
        assert_eq!(
            flood_of(true, flood),
            Flood {
                unlocated: true,
                ..Flood::default()
            }
        );
    }
}

#[test]
fn a_latched_lockout_with_dry_floors_is_not_a_leak() {
    let latched = json!({"probes": {"reservoir": false, "sump": false}, "latched": true});
    assert_eq!(
        flood_of(false, Some(latched)),
        Flood {
            latched: true,
            ..Flood::default()
        }
    );
}

#[test]
fn rejects_answers_that_are_not_telemetry() {
    assert!(parse_snapshot("{\"error\":\"unauthorized\"}".into()).is_err());
}

#[test]
fn the_placeholder_served_before_the_first_sample_carries_no_vitals() {
    let raw = payload(false, None).replace("\"uptime_seconds\":42", "\"uptime_seconds\":0");
    assert!(raw.contains("\"uptime_seconds\":0"));
    assert_eq!(parse_snapshot(raw).unwrap().reading.vitals, None);
}

fn broken_controller() -> String {
    json!({
        "system_health": {
            "uptime_seconds": 42,
            "storage_records": [{"record": "heat_rec", "state": "unreadable"}],
        },
        "temperature": {"tank_celsius": 26.5, "sump_celsius": 26.4},
        "heaters": {
            "tank": {"fault": "probe_divergence"},
            "sump": {"fault": "probe_divergence"},
        },
        "pumps": {"circulation_starved": true, "return_held_after_drain": true, "level_sensors_suspect": true},
        "water_level": {"expander": {"state": "unreachable", "restores": 0}},
        "reservoir": {"fault": "overtime"},
        "co2": {"ph_latched": false, "fault": "output_error"},
        "leak_detected": false,
    })
    .to_string()
}

fn faults_of(raw: String) -> Vec<(Notice, String)> {
    parse_snapshot(raw)
        .unwrap()
        .reading
        .vitals
        .unwrap()
        .faults
        .into_iter()
        .map(|fault| {
            let subject = fault.subject.map(|subject| subject.as_str().to_owned());
            (fault.notice, subject.unwrap_or_default())
        })
        .collect()
}

#[test]
fn reads_every_fault_the_controller_reports() {
    let expected = [
        (Notice::HeaterProbeDivergence, ""),
        (Notice::CirculationStarved, ""),
        (Notice::ReturnHeld, ""),
        (Notice::LevelSensorsSuspect, ""),
        (Notice::ExpanderUnavailable, ""),
        (Notice::BarrelFault, "overtime"),
        (Notice::Co2ValveFault, ""),
        (Notice::StorageFault, "heat_rec"),
    ]
    .map(|(notice, subject)| (notice, subject.to_owned()));
    assert_eq!(faults_of(broken_controller()), expected);
}

#[test]
fn names_the_heater_and_ignores_a_disabled_one() {
    let raw = broken_controller()
        .replacen("\"probe_divergence\"", "\"unavailable\"", 1)
        .replacen("\"probe_divergence\"", "\"over_temperature\"", 1);
    let heaters: Vec<_> = faults_of(raw)
        .into_iter()
        .filter(|(notice, _)| notice.topic() == Topic::Heaters)
        .collect();
    assert_eq!(heaters.len(), 1, "{heaters:?}");
    assert_eq!(heaters[0].0, Notice::HeaterOverTemperature);
}

#[test]
fn older_controllers_without_those_fields_report_no_faults() {
    let raw = json!({
        "system_health": {"uptime_seconds": 42},
        "temperature": {"tank_celsius": 26.5, "sump_celsius": 26.4, "sensors_healthy": true},
        "co2": {"ph_latched": false},
        "leak_detected": false,
    })
    .to_string();
    assert!(faults_of(raw).is_empty());
}

fn probes(tank: Option<f64>, sump: Option<f64>, available: Option<bool>) -> serde_json::Value {
    let mut temperature = json!({"tank_celsius": tank, "sump_celsius": sump});
    if let Some(available) = available {
        temperature["available"] = json!(available);
    }
    json!({
        "system_health": {"uptime_seconds": 42},
        "temperature": temperature,
        "heaters": {
            "tank": {"fault": "sensor_fault"},
            "sump": {"fault": "sensor_fault"},
        },
        "co2": {"ph_latched": false},
        "leak_detected": false,
    })
}

fn probe_faults(body: serde_json::Value) -> Vec<(Notice, String)> {
    faults_of(body.to_string())
        .into_iter()
        .filter(|(notice, _)| *notice == Notice::TemperatureProbeLost)
        .collect()
}

fn lost(subject: &str) -> Vec<(Notice, String)> {
    vec![(Notice::TemperatureProbeLost, subject.to_owned())]
}

#[test]
fn a_probe_without_a_reading_is_named() {
    assert_eq!(
        probe_faults(probes(None, Some(26.4), Some(true))),
        lost("tank")
    );
    assert_eq!(
        probe_faults(probes(Some(26.5), None, Some(true))),
        lost("sump")
    );
}

#[test]
fn both_probes_missing_is_the_bus() {
    assert_eq!(probe_faults(probes(None, None, Some(true))), lost(""));
}

#[test]
fn disabled_probes_report_nothing() {
    assert!(probe_faults(probes(None, None, Some(false))).is_empty());
    assert!(probe_faults(probes(Some(26.5), Some(26.4), Some(true))).is_empty());
}

#[test]
fn telemetry_without_the_available_field_assumes_probes_are_enabled() {
    assert_eq!(probe_faults(probes(None, None, None)), lost(""));
}

#[test]
fn a_lost_probe_hides_the_heater_sensor_fault_of_its_zone() {
    let heater_faults = |body| -> Vec<(Notice, String)> {
        faults_of(body)
            .into_iter()
            .filter(|(notice, _)| *notice == Notice::HeaterSensorFault)
            .collect()
    };
    let sensor = |subject: &str| vec![(Notice::HeaterSensorFault, subject.to_owned())];
    assert_eq!(
        heater_faults(probes(None, Some(26.4), Some(true)).to_string()),
        sensor("sump")
    );
    assert_eq!(
        heater_faults(probes(Some(26.5), None, Some(true)).to_string()),
        sensor("tank")
    );
    assert!(heater_faults(probes(None, None, Some(true)).to_string()).is_empty());
    assert_eq!(
        heater_faults(probes(Some(26.5), Some(26.4), Some(true)).to_string()),
        [sensor("tank"), sensor("sump")].concat()
    );
}

#[test]
fn disabled_probes_still_report_the_heater_sensor_fault() {
    let heater_faults: Vec<_> = faults_of(probes(None, None, Some(false)).to_string())
        .into_iter()
        .filter(|(notice, _)| *notice == Notice::HeaterSensorFault)
        .collect();
    assert_eq!(
        heater_faults,
        [
            (Notice::HeaterSensorFault, "tank".to_owned()),
            (Notice::HeaterSensorFault, "sump".to_owned()),
        ]
    );
}

#[test]
fn a_lost_probe_does_not_hide_the_probe_divergence() {
    let mut body = probes(None, Some(26.4), Some(true));
    body["heaters"]["tank"]["fault"] = json!("probe_divergence");
    let faults = faults_of(body.to_string());
    assert!(faults.contains(&(Notice::HeaterProbeDivergence, String::new())));
    assert!(faults.contains(&(Notice::TemperatureProbeLost, "tank".to_owned())));
}

fn debug_of(payload: &serde_json::Value) -> bool {
    parse_snapshot(payload.to_string())
        .unwrap()
        .reading
        .vitals
        .unwrap()
        .debug
}

#[test]
fn a_debug_run_mode_marks_the_vitals() {
    let mut payload: serde_json::Value = serde_json::from_str(&payload(false, None)).unwrap();
    payload["run_mode"] = "debug".into();
    assert!(debug_of(&payload));
}

#[test]
fn normal_or_missing_run_mode_is_not_debug() {
    let mut payload: serde_json::Value = serde_json::from_str(&payload(false, None)).unwrap();
    assert!(!debug_of(&payload));
    payload["run_mode"] = "normal".into();
    assert!(!debug_of(&payload));
}

fn with_floats(floats: serde_json::Value) -> String {
    let mut body: serde_json::Value = serde_json::from_str(&payload(false, None)).unwrap();
    body["floats"] = floats;
    body.to_string()
}

fn two_tripped(power_suspect: bool, suspects: &[&str]) -> serde_json::Value {
    json!({
        "available": true,
        "sump_min": "tripped",
        "sump_max": "ok",
        "reservoir_min": "tripped",
        "reservoir_max": "ok",
        "power_suspect": power_suspect,
        "suspect_sensors": suspects,
    })
}

#[test]
fn names_every_tripped_float_and_suspect_sensor() {
    let found = faults_of(with_floats(two_tripped(false, &["sump_pump"])));
    let expected = [
        (Notice::FloatTripped, "sump_min"),
        (Notice::FloatTripped, "reservoir_min"),
        (Notice::FloatSensorMismatch, "sump_pump"),
    ]
    .map(|(notice, subject)| (notice, subject.to_owned()));
    assert_eq!(found, expected);
}

#[test]
fn lost_float_power_is_one_notice_instead_of_trips_and_mismatches() {
    let found = faults_of(with_floats(two_tripped(true, &["sump_pump"])));
    assert_eq!(found, [(Notice::FloatsPowerSuspect, String::new())]);
}

#[test]
fn unreadable_floats_report_only_that() {
    let found = faults_of(with_floats(json!({
        "available": false,
        "sump_min": null,
        "sump_max": null,
        "reservoir_min": null,
        "reservoir_max": null,
        "power_suspect": false,
        "suspect_sensors": ["sump_pump"],
    })));
    assert_eq!(found, [(Notice::FloatsUnavailable, String::new())]);
}

#[test]
fn healthy_floats_report_nothing() {
    let healthy = json!({
        "available": true,
        "sump_min": "ok",
        "sump_max": "ok",
        "reservoir_min": "ok",
        "reservoir_max": "ok",
        "power_suspect": false,
        "suspect_sensors": [],
    });
    assert!(faults_of(with_floats(healthy)).is_empty());
}

#[test]
fn floats_from_a_controller_without_suspect_fields_still_report_trips() {
    let found = faults_of(with_floats(json!({
        "available": true,
        "sump_min": "tripped",
        "sump_max": "ok",
        "reservoir_min": "ok",
        "reservoir_max": "ok",
    })));
    assert_eq!(found, [(Notice::FloatTripped, "sump_min".to_owned())]);
}

fn restarted(last_reset: serde_json::Value, run_mode: Option<&str>) -> Option<Boot> {
    let mut body: serde_json::Value = serde_json::from_str(&payload(false, None)).unwrap();
    body["system_health"]["last_reset"] = last_reset;
    if let Some(mode) = run_mode {
        body["run_mode"] = json!(mode);
    }
    parse_snapshot(body.to_string()).unwrap().reading.boot
}

#[test]
fn a_watchdog_restart_names_the_stalled_loop() {
    let boot = restarted(
        json!({"reason": "task_watchdog", "unexpected": true, "stalled_loop": "lighting", "boot_id": 7}),
        None,
    );
    assert_eq!(
        boot,
        Some(Boot {
            id: 7,
            unexpected: true,
            cause: Subject::new("task_watchdog:lighting"),
            debug: false,
        })
    );
}

#[test]
fn an_expected_restart_is_reported_without_a_stalled_loop() {
    let boot = restarted(
        json!({"reason": "power_on", "unexpected": false, "stalled_loop": null, "boot_id": 9}),
        None,
    )
    .unwrap();
    assert_eq!(boot.cause, Subject::new("power_on"));
    assert!(!boot.unexpected);
}

#[test]
fn a_restart_in_debug_mode_is_marked_as_debug() {
    let boot = restarted(
        json!({"reason": "panic", "unexpected": true, "stalled_loop": null, "boot_id": 3}),
        Some("debug"),
    )
    .unwrap();
    assert!(boot.debug);
}

#[test]
fn older_firmware_reports_no_restart() {
    assert_eq!(
        parse_snapshot(payload(false, None)).unwrap().reading.boot,
        None
    );
}
