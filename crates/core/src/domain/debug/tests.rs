use std::time::Duration;

use super::{validate_level, DebugGroup, DebugLimits, DebugOutput};
use crate::domain::heater::HeaterId;
use crate::domain::lighting::RgbwChannel;
use crate::domain::pump::PumpId;
use crate::domain::reservoir::ReservoirChannel;

const LIMITS: DebugLimits = DebugLimits {
    output: Duration::from_secs(600),
    heater: Duration::from_secs(120),
};

#[test]
fn lists_sixteen_outputs_in_contract_order() {
    let ids: Vec<(DebugGroup, &str)> = DebugOutput::ALL
        .iter()
        .map(|output| (output.group(), output.id()))
        .collect();

    assert_eq!(
        ids,
        vec![
            (DebugGroup::Pumps, "return"),
            (DebugGroup::Pumps, "uv"),
            (DebugGroup::Pumps, "makeup"),
            (DebugGroup::Pumps, "drain"),
            (DebugGroup::Reservoir, "ro_valve"),
            (DebugGroup::Reservoir, "booster"),
            (DebugGroup::Reservoir, "tap_valve"),
            (DebugGroup::Reservoir, "mixer"),
            (DebugGroup::Heaters, "tank"),
            (DebugGroup::Heaters, "sump"),
            (DebugGroup::Rgbw, "red"),
            (DebugGroup::Rgbw, "green"),
            (DebugGroup::Rgbw, "blue"),
            (DebugGroup::Rgbw, "white"),
            (DebugGroup::SumpLight, "light"),
            (DebugGroup::Co2, "valve"),
        ]
    );
}

#[test]
fn index_matches_the_position_in_all() {
    for (position, output) in DebugOutput::ALL.into_iter().enumerate() {
        assert_eq!(output.index(), position);
    }
}

#[test]
fn groups_serialize_in_snake_case() {
    assert_eq!(
        serde_json::to_value(DebugGroup::SumpLight).unwrap(),
        "sump_light"
    );
    assert_eq!(serde_json::to_value(DebugGroup::Co2).unwrap(), "co2");
}

#[test]
fn the_co2_valve_is_an_on_off_output_with_the_output_limit() {
    assert_eq!(
        LIMITS.duration(DebugOutput::Co2, None),
        Ok(Duration::from_secs(600))
    );
    assert!(validate_level(DebugOutput::Co2, 50).is_err());
    assert!(!DebugOutput::Co2.is_pwm());
    assert!(!DebugOutput::Co2.is_light());
}

#[test]
fn a_missing_duration_uses_the_output_limit() {
    assert_eq!(
        LIMITS.duration(DebugOutput::Pump(PumpId::Return), None),
        Ok(Duration::from_secs(600))
    );
    assert_eq!(
        LIMITS.duration(DebugOutput::Heater(HeaterId::Tank), None),
        Ok(Duration::from_secs(120))
    );
}

#[test]
fn a_duration_within_the_limit_is_kept() {
    assert_eq!(
        LIMITS.duration(DebugOutput::Rgbw(RgbwChannel::Red), Some(600)),
        Ok(Duration::from_secs(600))
    );
    assert_eq!(
        LIMITS.duration(DebugOutput::Heater(HeaterId::Sump), Some(1)),
        Ok(Duration::from_secs(1))
    );
}

#[test]
fn a_duration_over_the_limit_is_rejected_not_clamped() {
    assert!(LIMITS
        .duration(DebugOutput::Reservoir(ReservoirChannel::Mixer), Some(601))
        .is_err());
    assert!(LIMITS
        .duration(DebugOutput::Heater(HeaterId::Tank), Some(121))
        .is_err());
}

#[test]
fn a_zero_duration_is_rejected() {
    assert!(LIMITS.duration(DebugOutput::SumpLight, Some(0)).is_err());
}

#[test]
fn switches_accept_only_off_or_full() {
    let pump = DebugOutput::Pump(PumpId::Drain);

    assert_eq!(validate_level(pump, 0), Ok(()));
    assert_eq!(validate_level(pump, 100), Ok(()));
    assert!(validate_level(pump, 40).is_err());
}

#[test]
fn rgbw_accepts_any_duty_up_to_one_hundred() {
    let red = DebugOutput::Rgbw(RgbwChannel::Red);

    assert_eq!(validate_level(red, 40), Ok(()));
    assert_eq!(validate_level(red, 100), Ok(()));
    assert!(validate_level(red, 101).is_err());
}

mod dto {
    use crate::domain::debug::{
        DebugBlockedDto, DebugBlocker, DebugGroup, DebugInterlocksDto, DebugOutputDto,
        DebugStateDto,
    };

    #[test]
    fn serializes_to_the_contract_shape() {
        let state = DebugStateDto {
            interlocks: DebugInterlocksDto {
                enabled: true,
                blocked: vec![DebugBlockedDto {
                    group: DebugGroup::Pumps,
                    id: "return",
                    reason: DebugBlocker::SumpLow,
                }],
            },
            outputs: vec![DebugOutputDto {
                group: DebugGroup::Rgbw,
                id: "red",
                on: true,
                duty_percent: Some(40),
                remaining_s: Some(512),
                fault: None,
            }],
        };

        let value = serde_json::to_value(&state).unwrap();

        assert_eq!(value["interlocks"]["enabled"], true);
        assert_eq!(value["interlocks"]["blocked"][0]["group"], "pumps");
        assert_eq!(value["interlocks"]["blocked"][0]["reason"], "sump_low");
        assert_eq!(value["outputs"][0]["group"], "rgbw");
        assert_eq!(value["outputs"][0]["duty_percent"], 40);
        assert_eq!(value["outputs"][0]["remaining_s"], 512);
        assert!(value["outputs"][0]["fault"].is_null());
    }
}
