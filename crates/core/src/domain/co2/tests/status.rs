use crate::domain::co2::{
    Co2Fault, Co2Lockout, Co2Mode, Co2OverrideState, Co2Reason, Co2StatusDto, Co2Window, PhLatch,
    SetCo2LockRequest, SetCo2OverrideRequest,
};

const SPEC_EXAMPLE: &str = r#"{
  "open": false,
  "reason": "ph_low",
  "mode": "auto",
  "override_expires_in_s": null,
  "manual_lock": false,
  "ph_latch": { "tripped_at_epoch_s": 1796380000, "ph": 6.31 },
  "window": { "opens_at_min": 330, "closes_at_min": 915 },
  "fault": null
}"#;

#[test]
fn every_reason_is_named_like_its_json() {
    let expected = [
        (Co2Reason::ManualLock, "manual_lock"),
        (Co2Reason::PhLow, "ph_low"),
        (Co2Reason::Leak, "leak"),
        (Co2Reason::SnapshotStale, "snapshot_stale"),
        (Co2Reason::FloodUnavailable, "flood_unavailable"),
        (Co2Reason::PhUnavailable, "ph_unavailable"),
        (Co2Reason::PumpsUnsupervised, "pumps_unsupervised"),
        (Co2Reason::ReturnOff, "return_off"),
        (Co2Reason::TankOverflow, "tank_overflow"),
        (Co2Reason::CirculationStarved, "circulation_starved"),
        (Co2Reason::WaterMoving, "water_moving"),
        (Co2Reason::ManualOff, "manual_off"),
        (Co2Reason::TimeUnavailable, "time_unavailable"),
        (Co2Reason::OutsideWindow, "outside_window"),
    ];

    for (reason, name) in expected {
        assert_eq!(reason.name(), name);
        assert_eq!(
            serde_json::to_value(reason).expect("serializes"),
            serde_json::Value::from(name)
        );
        assert_eq!(
            serde_json::from_value::<Co2Reason>(serde_json::Value::from(name))
                .expect("deserializes"),
            reason
        );
    }
}

#[test]
fn mode_reflects_the_override() {
    assert_eq!(Co2Mode::from_override(None), Co2Mode::Auto);
    assert_eq!(
        Co2Mode::from_override(Some(Co2OverrideState::On)),
        Co2Mode::ManualOn
    );
    assert_eq!(
        Co2Mode::from_override(Some(Co2OverrideState::Off)),
        Co2Mode::ManualOff
    );
}

#[test]
fn modes_faults_and_override_states_use_snake_case() {
    assert_eq!(
        serde_json::to_value(Co2Mode::ManualOn).expect("serializes"),
        "manual_on"
    );
    assert_eq!(
        serde_json::to_value(Co2Mode::ManualOff).expect("serializes"),
        "manual_off"
    );
    assert_eq!(
        serde_json::to_value(Co2Fault::OutputError).expect("serializes"),
        "output_error"
    );
    assert_eq!(
        serde_json::to_value(Co2OverrideState::On).expect("serializes"),
        "on"
    );
    assert_eq!(
        serde_json::to_value(Co2OverrideState::Off).expect("serializes"),
        "off"
    );
}

#[test]
fn a_fresh_lockout_blocks_nothing() {
    assert_eq!(
        Co2Lockout::default(),
        Co2Lockout {
            manual_lock: false,
            ph_latch: None,
        }
    );
}

#[test]
fn the_safe_lockout_is_manually_locked_without_a_latch() {
    assert_eq!(
        Co2Lockout::SAFE,
        Co2Lockout {
            manual_lock: true,
            ph_latch: None,
        }
    );
}

#[test]
fn a_lockout_round_trips_through_json() {
    let lockout = Co2Lockout {
        manual_lock: true,
        ph_latch: Some(PhLatch {
            tripped_at_epoch_s: None,
            ph: 6.25,
        }),
    };

    let json = serde_json::to_value(lockout).expect("serializes");

    assert_eq!(
        json["ph_latch"]["tripped_at_epoch_s"],
        serde_json::Value::Null
    );
    assert_eq!(
        serde_json::from_value::<Co2Lockout>(json).expect("deserializes"),
        lockout
    );
}

#[test]
fn the_spec_status_example_parses() {
    let status: Co2StatusDto = serde_json::from_str(SPEC_EXAMPLE).expect("parses");

    assert!(!status.open);
    assert_eq!(status.reason, Some(Co2Reason::PhLow));
    assert_eq!(status.mode, Co2Mode::Auto);
    assert_eq!(status.override_expires_in_s, None);
    assert!(!status.manual_lock);
    assert_eq!(
        status.window,
        Some(Co2Window {
            opens_at_min: 330,
            closes_at_min: 915,
        })
    );
    assert_eq!(status.fault, None);

    let latch = status.ph_latch.expect("latched");
    assert_eq!(latch.tripped_at_epoch_s, Some(1_796_380_000));
    assert!((latch.ph - 6.31).abs() < 1e-4, "ph {}", latch.ph);
}

#[test]
fn a_status_serializes_back_to_the_spec_shape() {
    let status: Co2StatusDto = serde_json::from_str(SPEC_EXAMPLE).expect("parses");

    let json = serde_json::to_value(status).expect("serializes");
    let expected: serde_json::Value = serde_json::from_str(SPEC_EXAMPLE).expect("parses");

    for field in [
        "open",
        "reason",
        "mode",
        "override_expires_in_s",
        "manual_lock",
        "window",
        "fault",
    ] {
        assert_eq!(json[field], expected[field], "field {field}");
    }
    assert_eq!(
        json["ph_latch"]["tripped_at_epoch_s"],
        expected["ph_latch"]["tripped_at_epoch_s"]
    );
    let ph = json["ph_latch"]["ph"].as_f64().expect("number");
    assert!((ph - 6.31).abs() < 1e-4, "ph {ph}");
}

#[test]
fn an_override_request_needs_both_fields() {
    let request: SetCo2OverrideRequest =
        serde_json::from_str(r#"{"state":"on","duration_s":600}"#).expect("parses");

    assert_eq!(
        request,
        SetCo2OverrideRequest {
            state: Co2OverrideState::On,
            duration_s: 600,
        }
    );
    assert!(serde_json::from_str::<SetCo2OverrideRequest>(r#"{"state":"off"}"#).is_err());
    assert!(serde_json::from_str::<SetCo2OverrideRequest>(r#"{"duration_s":60}"#).is_err());
    assert!(
        serde_json::from_str::<SetCo2OverrideRequest>(r#"{"state":"auto","duration_s":60}"#)
            .is_err()
    );
}

#[test]
fn a_lock_request_carries_the_flag() {
    let request: SetCo2LockRequest = serde_json::from_str(r#"{"locked":true}"#).expect("parses");

    assert_eq!(request, SetCo2LockRequest { locked: true });
    assert!(serde_json::from_str::<SetCo2LockRequest>("{}").is_err());
}
