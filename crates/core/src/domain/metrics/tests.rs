use super::WaterTemperature;

#[test]
fn rejects_nan() {
    assert!(WaterTemperature::new(f32::NAN).is_err());
}

#[test]
fn rejects_power_on_reset_sentinel() {
    assert!(WaterTemperature::new(85.0).is_err());
}

#[test]
fn rejects_physically_impossible() {
    assert!(WaterTemperature::new(-40.0).is_err());
    assert!(WaterTemperature::new(150.0).is_err());
}

#[test]
fn accepts_dangerously_cold_reading() {
    let t = WaterTemperature::new(21.0).expect("21 °C is a real reading, not an error");
    assert_eq!(t.as_celsius(), 21.0);
    assert!(!t.is_within_safe_range());
}

#[test]
fn accepts_dangerously_hot_reading() {
    let t = WaterTemperature::new(34.0).expect("34 °C is a real reading, not an error");
    assert!(!t.is_within_safe_range());
}

#[test]
fn safe_range_is_inclusive_at_both_ends() {
    assert!(WaterTemperature::new(24.0).unwrap().is_within_safe_range());
    assert!(WaterTemperature::new(31.0).unwrap().is_within_safe_range());
    assert!(WaterTemperature::new(27.5).unwrap().is_within_safe_range());
}

mod water_level {
    use crate::domain::metrics::{TankTelemetryDto, WaterLevelEntryDto, WaterLevelMetricsDto};
    use crate::domain::water::{
        ExpanderState, ExpanderStatus, WaterLevelRole, WaterLevelSnapshot, WaterLevelState,
    };

    #[test]
    fn levels_from_a_snapshot_carry_no_expander_state() {
        assert_eq!(
            WaterLevelMetricsDto::from(&WaterLevelSnapshot::dry()).expander,
            None
        );
    }

    #[test]
    fn an_absent_expander_state_is_left_out_of_the_json() {
        let json = serde_json::to_value(WaterLevelMetricsDto::UNAVAILABLE).expect("serializes");

        assert!(json.get("expander").is_none(), "got: {json}");
    }

    #[test]
    fn the_expander_state_is_serialized_with_the_levels() {
        let dto = WaterLevelMetricsDto {
            expander: Some(ExpanderStatus {
                state: ExpanderState::Unreachable,
                restores: 3,
            }),
            ..WaterLevelMetricsDto::UNAVAILABLE
        };

        let json = serde_json::to_value(dto).expect("serializes");

        assert_eq!(
            json["expander"],
            serde_json::json!({ "state": "unreachable", "restores": 3 })
        );
    }

    #[test]
    fn levels_from_firmware_without_the_expander_field_still_parse() {
        let mut json = serde_json::to_value(WaterLevelMetricsDto::UNAVAILABLE).expect("serializes");
        json.as_object_mut().unwrap().remove("expander");
        assert!(json.get("expander").is_none());

        let parsed: WaterLevelMetricsDto = serde_json::from_value(json).expect("parses");

        assert_eq!(parsed.expander, None);
    }

    #[test]
    fn an_empty_snapshot_reports_no_water_and_no_health() {
        let dto = TankTelemetryDto::empty();

        for entry in [
            dto.water_level.sump_mechanical,
            dto.water_level.sump_biological,
            dto.water_level.sump_pump,
            dto.water_level.main_tank,
            dto.water_level.sump_reserve,
            dto.water_level.sump_return_level,
            dto.water_level.reservoir_ready,
            dto.water_level.reservoir_full,
        ] {
            assert_eq!(
                entry,
                WaterLevelEntryDto {
                    wet: false,
                    faulty: false
                }
            );
        }
        assert!(
            !dto.water_level.sensors_healthy,
            "nothing has been sampled yet, so no sensor is known to be healthy"
        );
    }

    #[test]
    fn each_role_maps_to_its_own_field() {
        let mut snapshot = WaterLevelSnapshot::dry();
        snapshot.sensors[WaterLevelRole::SumpPump.index()].state = WaterLevelState::Wet;
        snapshot.sensors[WaterLevelRole::MainTank.index()].state = WaterLevelState::Wet;
        snapshot.sensors[WaterLevelRole::SumpReserve.index()].state = WaterLevelState::Wet;
        snapshot.sensors[WaterLevelRole::SumpReturnLevel.index()].state = WaterLevelState::Wet;
        snapshot.sensors[WaterLevelRole::ReservoirFull.index()].faulty = true;

        let dto = WaterLevelMetricsDto::from(&snapshot);

        assert!(dto.sump_pump.wet);
        assert!(dto.main_tank.wet);
        assert!(dto.sump_reserve.wet);
        assert!(dto.sump_return_level.wet);
        assert!(!dto.sump_mechanical.wet);
        assert!(!dto.sump_biological.wet);
        assert!(!dto.reservoir_ready.wet);
        assert!(dto.reservoir_full.faulty);
        assert!(!dto.reservoir_ready.faulty);
    }

    #[test]
    fn every_role_has_its_own_slot() {
        assert_eq!(WaterLevelRole::COUNT, 8);
        for (slot, role) in WaterLevelRole::ALL.into_iter().enumerate() {
            assert_eq!(role.index(), slot, "{role:?}");
        }
    }

    #[test]
    fn the_ato_reads_low_only_from_the_pump_chamber() {
        let mut snapshot = WaterLevelSnapshot::dry();
        assert!(snapshot.sump_water_low());

        snapshot.sensors[WaterLevelRole::SumpPump.index()].state = WaterLevelState::Wet;
        assert!(!snapshot.sump_water_low());
    }

    #[test]
    fn a_faulty_sensor_is_reported_and_clears_the_health_flag() {
        let mut snapshot = WaterLevelSnapshot::dry();
        snapshot.sensors[WaterLevelRole::SumpBiological.index()].faulty = true;

        let dto = WaterLevelMetricsDto::from(&snapshot);

        assert!(dto.sump_biological.faulty);
        assert!(!dto.sump_mechanical.faulty);
        assert!(
            !dto.sensors_healthy,
            "one faulty sensor makes the whole group unhealthy"
        );
    }

    #[test]
    fn a_fully_working_group_is_healthy() {
        let dto = WaterLevelMetricsDto::from(&WaterLevelSnapshot::dry());

        assert!(dto.sensors_healthy);
    }
}

mod ph {
    use crate::domain::metrics::Ph;

    #[test]
    fn accepts_the_full_measurable_range() {
        for value in [0.0, 4.0, 7.0, 8.2, 14.0] {
            assert!(Ph::new(value).is_ok(), "{value} must be accepted");
        }
    }

    #[test]
    fn rejects_values_outside_the_scale() {
        assert!(Ph::new(-0.1).is_err());
        assert!(Ph::new(14.1).is_err());
    }

    #[test]
    fn rejects_nan() {
        assert!(Ph::new(f32::NAN).is_err());
    }

    #[test]
    fn rejects_infinity() {
        assert!(Ph::new(f32::INFINITY).is_err());
        assert!(Ph::new(f32::NEG_INFINITY).is_err());
    }

    #[test]
    fn keeps_the_value_it_was_given() {
        let ph = Ph::new(6.85).expect("valid");
        assert_eq!(ph.value(), 6.85);
    }
}

use super::Tds;

#[test]
fn accepts_a_reading_inside_the_rated_range() {
    let reading = Tds::new(420.0).expect("valid reading");

    assert_eq!(reading.as_ppm(), 420.0);
    assert!(reading.is_within_rated_range());
}

#[test]
fn accepts_a_reading_above_the_rated_range_but_flags_it() {
    let reading = Tds::new(1_100.0).expect("the board can read past its rating");

    assert!(!reading.is_within_rated_range());
}

#[test]
fn accepts_a_dry_probe_reading_zero() {
    assert!(Tds::new(0.0).is_ok());
}

#[test]
fn rejects_a_reading_beyond_what_the_board_can_produce() {
    assert!(Tds::new(1_300.0).is_err());
}

#[test]
fn rejects_a_negative_reading() {
    assert!(Tds::new(-1.0).is_err());
}

#[test]
fn rejects_non_finite_readings() {
    assert!(Tds::new(f32::NAN).is_err());
    assert!(Tds::new(f32::INFINITY).is_err());
}

use super::Co2MetricsDto;
use crate::domain::co2::{Co2Fault, Co2Mode};

#[test]
fn co2_metrics_from_older_firmware_default_to_unavailable() {
    let old = serde_json::json!({
        "solenoid_open": false,
        "current_ph": 6.9,
        "drop_checker_ph_target": null,
        "ph_electrode_health": 0.98
    });

    let metrics: Co2MetricsDto = serde_json::from_value(old).expect("older shape parses");

    assert!(!metrics.available);
    assert_eq!(metrics.mode, Co2Mode::Auto);
    assert_eq!(metrics.reason, None);
    assert!(!metrics.manual_lock);
    assert!(!metrics.ph_latched);
    assert_eq!(metrics.fault, None);
}

#[test]
fn co2_metrics_carry_the_valve_fault() {
    let frame = serde_json::json!({
        "solenoid_open": true,
        "current_ph": 6.9,
        "ph_electrode_health": 0.98,
        "available": true,
        "fault": "output_error"
    });

    let metrics: Co2MetricsDto = serde_json::from_value(frame).expect("parses");

    assert_eq!(metrics.fault, Some(Co2Fault::OutputError));
    assert_eq!(
        serde_json::to_value(&metrics).expect("serializes")["fault"],
        "output_error"
    );
}
