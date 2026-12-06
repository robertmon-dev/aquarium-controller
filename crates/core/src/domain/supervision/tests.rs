use super::*;

#[test]
fn unexpected_resets_are_faults_not_deliberate_starts() {
    for reason in [
        ResetReason::Panic,
        ResetReason::TaskWatchdog,
        ResetReason::InterruptWatchdog,
        ResetReason::OtherWatchdog,
        ResetReason::Brownout,
    ] {
        assert!(reason.is_unexpected(), "{reason:?}");
    }
    for reason in [
        ResetReason::PowerOn,
        ResetReason::Software,
        ResetReason::External,
        ResetReason::DeepSleep,
        ResetReason::Unknown,
    ] {
        assert!(!reason.is_unexpected(), "{reason:?}");
    }
}

#[test]
fn loop_codes_round_trip_and_reject_unknown_codes() {
    for name in LoopName::ALL {
        assert_eq!(LoopName::from_code(name.code()), Some(name));
    }
    assert_eq!(LoopName::from_code(0), None);
    assert_eq!(LoopName::from_code(200), None);
}

#[test]
fn last_reset_dto_carries_the_unexpected_flag() {
    let dto = LastResetDto::from(LastReset {
        reason: ResetReason::TaskWatchdog,
        stalled_loop: Some(LoopName::SumpLight),
        boot_id: 7,
    });
    let json = serde_json::to_value(dto).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "reason": "task_watchdog",
            "unexpected": true,
            "stalled_loop": "sump_light",
            "boot_id": 7
        })
    );
}

#[test]
fn watchdog_dto_serializes_in_snake_case() {
    let dto = WatchdogDto {
        state: WatchdogState::Stalled,
        loops: vec![LoopHealthDto {
            name: LoopName::Telemetry,
            silent_ms: 12_000,
            max_silent_ms: 12_000,
            budget_ms: 10_000,
        }],
    };
    let json = serde_json::to_value(&dto).unwrap();
    assert_eq!(json["state"], "stalled");
    assert_eq!(json["loops"][0]["name"], "telemetry");
    assert_eq!(json["loops"][0]["budget_ms"], 10_000);
}

#[test]
fn system_health_without_the_new_fields_still_parses() {
    let json = serde_json::json!({
        "uptime_seconds": 5,
        "wifi_rssi_dbm": null,
        "free_heap_kb": 100
    });
    let health: crate::domain::metrics::SystemHealthDto = serde_json::from_value(json).unwrap();
    assert_eq!(health.last_reset, None);
    assert_eq!(health.watchdog, None);
}

#[test]
fn loop_names_serialize_as_their_as_str_form() {
    for name in LoopName::ALL {
        assert_eq!(serde_json::to_value(name).unwrap(), name.as_str());
    }
}
