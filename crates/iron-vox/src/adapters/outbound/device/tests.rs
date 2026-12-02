use serde_json::json;

use super::*;

fn payload(leak: bool, flood_latched: Option<bool>) -> String {
    let mut body = json!({
        "system_health": {"uptime_seconds": 42, "free_heap_kb": 100},
        "temperature": {"tank_celsius": 26.5, "sump_celsius": null, "sensors_healthy": true},
        "co2": {"solenoid_open": false, "ph_latched": true},
        "leak_detected": leak,
    });
    if let Some(latched) = flood_latched {
        body["flood"] = json!({"latched": latched});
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
            leak: false,
            tank_c: Some(26.5),
            sump_c: None,
            ph_latched: true,
        })
    );
    assert_eq!(snapshot.payload, raw);
}

#[test]
fn a_latched_flood_counts_as_a_leak() {
    for (leak, latched) in [(true, None), (false, Some(true))] {
        let snapshot = parse_snapshot(payload(leak, latched)).unwrap();
        assert!(snapshot.reading.vitals.unwrap().leak);
    }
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
