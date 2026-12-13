use super::*;
use crate::domain::heater::{HeaterFault, HeaterMode, HeaterStatus, HeatersStatus};
use crate::domain::lighting::ChannelLevels;
use crate::domain::metrics::{LightingMetricsDto, LightingProfile, SystemMode, WaterLevelEntryDto};
use crate::domain::pump::{
    OperationEvent, OperationKind, OperationRecord, OperationResult, OperationState,
    PumpsTelemetry, Supervision,
};
use crate::domain::reservoir::{
    FillEvent, FillFault, FillPhase, FillRecord, FillResult, FillTrigger, ReservoirTelemetry,
    RunningMarker,
};
use crate::domain::storage::{RecordFault, StorageRecordDto};
use crate::domain::sump_light::SumpLightStatus;
use crate::domain::water::{ExpanderState, ExpanderStatus};

fn populated() -> TankTelemetryDto {
    let mut dto = TankTelemetryDto::empty();

    dto.timestamp_epoch_s = 1_750_000_000;
    dto.system_health.uptime_seconds = 3600;
    dto.system_health.wifi_rssi_dbm = Some(-57);
    dto.system_health.free_heap_kb = 180;
    dto.system_health.min_free_stack_kb = Some(24);

    dto.temperature.tank_celsius = Some(26.5);
    dto.temperature.sump_celsius = Some(26.0);
    dto.heaters = HeatersStatus {
        tank: HeaterStatus {
            active: false,
            mode: HeaterMode::Auto,
            fault: None,
            override_expires_in_s: None,
            target_celsius: 27.0,
        },
        sump: HeaterStatus {
            active: true,
            mode: HeaterMode::Auto,
            fault: None,
            override_expires_in_s: None,
            target_celsius: 26.5,
        },
    };
    dto.temperature.sensors_healthy = true;

    dto.lighting.profile = LightingProfile::Daylight;
    dto.lighting.channels = ChannelLevels::new(5, 10, 25, 60);
    dto.lighting.available = true;

    dto.sump_light = SumpLightStatus {
        on: false,
        expires_in_s: None,
        available: true,
    };

    dto.water_level.available = true;
    dto.water_level.sump_pump = WaterLevelEntryDto {
        wet: true,
        faulty: false,
    };
    dto.water_level.main_tank = WaterLevelEntryDto {
        wet: false,
        faulty: true,
    };
    dto.water_level.reservoir_ready = WaterLevelEntryDto {
        wet: true,
        faulty: false,
    };

    dto
}

fn lines(dto: &TankTelemetryDto) -> Vec<String> {
    encode(dto)
        .expect("a dated snapshot must encode")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn an_undated_snapshot_is_refused() {
    let mut dto = populated();
    dto.timestamp_epoch_s = 0;

    assert!(
        encode(&dto).is_none(),
        "an unsynced clock must not produce points dated 1970"
    );
}

#[test]
fn every_line_carries_the_timestamp() {
    for line in lines(&populated()) {
        assert!(
            line.ends_with(" 1750000000"),
            "missing timestamp on: {line}"
        );
    }
}

#[test]
fn temperature_fields_are_encoded_with_their_types() {
    let encoded = encode(&populated()).expect("encodes");

    assert!(
        encoded.contains(
            "aquarium_temperature tank_c=26.5,sump_c=26,healthy=true,target_tank_c=27,target_sump_c=26.5,heater_tank=false,heater_sump=true,heater_fault=0i 1750000000"
        ),
        "got: {encoded}"
    );
}

#[test]
fn integers_carry_the_i_suffix() {
    let encoded = encode(&populated()).expect("encodes");

    assert!(
        encoded.contains(
            "aquarium_health uptime_s=3600i,rssi_dbm=-57i,free_heap_kb=180i,min_free_stack_kb=24i"
        ),
        "got: {encoded}"
    );
}

#[test]
fn an_unreadable_wifi_signal_is_omitted_rather_than_written_as_zero() {
    let mut dto = populated();
    dto.system_health.wifi_rssi_dbm = None;

    let encoded = encode(&dto).expect("encodes");

    assert!(
        encoded.contains("aquarium_health uptime_s=3600i,free_heap_kb=180i,min_free_stack_kb=24i"),
        "got: {encoded}"
    );
    assert!(!encoded.contains("rssi_dbm"), "got: {encoded}");
}

#[test]
fn the_lighting_profile_is_a_quoted_string() {
    let encoded = encode(&populated()).expect("encodes");

    assert!(
        encoded.contains(
            "aquarium_lighting profile=\"daylight\",red_pct=5i,green_pct=10i,blue_pct=25i,white_pct=60i,override=false,sump_light=false 1750000000"
        ),
        "got: {encoded}"
    );
}

#[test]
fn each_water_level_sensor_gets_its_own_tagged_line() {
    let encoded = encode(&populated()).expect("encodes");

    for sensor in [
        "sump_mechanical",
        "sump_biological",
        "sump_pump",
        "main_tank",
        "sump_reserve",
        "sump_return_level",
        "reservoir_ready",
        "reservoir_full",
    ] {
        assert!(
            encoded.contains(&format!("aquarium_water_level,sensor={sensor} ")),
            "no line for {sensor}: {encoded}"
        );
    }

    assert!(
        encoded.contains("aquarium_water_level,sensor=sump_pump wet=true,faulty=false"),
        "got: {encoded}"
    );
    assert!(
        encoded.contains("aquarium_water_level,sensor=main_tank wet=false,faulty=true"),
        "got: {encoded}"
    );
    assert!(
        encoded.contains("aquarium_water_level,sensor=reservoir_ready wet=true,faulty=false"),
        "got: {encoded}"
    );
}

#[test]
fn a_missing_reading_omits_the_field_rather_than_writing_zero() {
    let mut dto = populated();
    dto.temperature.tank_celsius = None;

    let encoded = encode(&dto).expect("encodes");

    assert!(
        !encoded.contains(" tank_c="),
        "a dead sensor must not read as 0 degrees: {encoded}"
    );
    assert!(encoded.contains("sump_c=26"), "got: {encoded}");
}

#[test]
fn a_non_finite_value_is_omitted() {
    let mut dto = populated();
    dto.heaters.tank.target_celsius = f32::NAN;

    let encoded = encode(&dto).expect("encodes");

    assert!(!encoded.contains("NaN"), "got: {encoded}");
    assert!(!encoded.contains("target_tank_c="), "got: {encoded}");
}

#[test]
fn a_field_set_that_dropped_everything_produces_no_line() {
    let mut fields = Fields::new();
    fields.optional_float("tank_c", None);
    fields.float("target_c", f32::INFINITY);

    assert!(
        line("aquarium_temperature", fields, 1_750_000_000).is_none(),
        "a line with no fields is invalid line protocol and Influx would reject the whole batch"
    );
}

#[test]
fn a_field_set_keeps_the_line_once_anything_survives() {
    let mut fields = Fields::new();
    fields.optional_float("tank_c", None);
    fields.boolean("healthy", false);

    assert_eq!(
        line("aquarium_temperature", fields, 1_750_000_000).as_deref(),
        Some("aquarium_temperature healthy=false 1750000000")
    );
}

#[test]
fn no_line_is_left_empty_or_trailing() {
    let encoded = encode(&populated()).expect("encodes");

    assert!(!encoded.is_empty());
    assert!(!encoded.ends_with('\n'), "got: {encoded:?}");
    for line in encoded.lines() {
        assert!(!line.trim().is_empty(), "blank line in: {encoded:?}");
    }
}

#[test]
fn filtration_is_exported() {
    let mut dto = populated();
    dto.filtration.flow_rate_lph = Some(420.5);
    dto.filtration.flow_ok = true;
    dto.filtration.filter_relay_active = true;

    let encoded = encode(&dto).expect("encodes");

    assert!(
        encoded.contains("aquarium_filtration flow_lph=420.5,flow_ok=true,relay=true"),
        "got: {encoded}"
    );
}

#[test]
fn a_dead_flow_sensor_omits_the_rate_but_keeps_the_line() {
    let mut dto = populated();
    dto.filtration.flow_rate_lph = None;
    dto.filtration.flow_ok = false;

    let encoded = encode(&dto).expect("encodes");

    assert!(!encoded.contains("flow_lph="), "got: {encoded}");
    assert!(
        encoded.contains("aquarium_filtration flow_ok=false"),
        "the relay state is still worth recording: {encoded}"
    );
}

#[test]
fn ato_is_exported_with_the_fill_duration_as_an_integer() {
    let mut dto = populated();
    dto.ato.sump_water_low = true;
    dto.ato.reservoir_empty = false;
    dto.ato.pump_active = true;
    dto.ato.last_fill_duration_ms = 4200;

    let encoded = encode(&dto).expect("encodes");

    assert!(
        encoded.contains(
            "aquarium_ato sump_low=true,reservoir_empty=false,pump_active=true,last_fill_ms=4200i"
        ),
        "got: {encoded}"
    );
}

#[test]
fn the_heater_state_is_exported() {
    let mut dto = populated();
    dto.heaters.tank.active = true;
    dto.heaters.sump.fault = Some(HeaterFault::SensorFault);

    let encoded = encode(&dto).expect("encodes");

    assert!(encoded.contains("heater_tank=true"), "got: {encoded}");
    assert!(encoded.contains("heater_fault=1i"), "got: {encoded}");
}

#[test]
fn an_output_error_counts_as_a_heater_fault() {
    let mut dto = populated();
    dto.heaters.tank.fault = Some(HeaterFault::OutputError);
    dto.heaters.sump.fault = Some(HeaterFault::OverTemperature);

    let encoded = encode(&dto).expect("encodes");

    assert!(encoded.contains("heater_fault=2i"), "got: {encoded}");
}

#[test]
fn the_system_mode_is_a_quoted_string() {
    let mut dto = populated();
    dto.system_mode = SystemMode::EmergencyLockout;

    let encoded = encode(&dto).expect("encodes");

    assert!(
        encoded.contains("mode=\"emergency_lockout\""),
        "got: {encoded}"
    );
}

#[test]
fn the_leak_flag_and_water_sensor_health_ride_on_the_health_line() {
    let mut dto = populated();
    dto.leak_detected = true;
    dto.water_level.sensors_healthy = false;

    let encoded = encode(&dto).expect("encodes");

    let health = encoded
        .lines()
        .find(|line| line.starts_with("aquarium_health "))
        .expect("a health line");

    assert!(health.contains("leak=true"), "got: {health}");
    assert!(health.contains("water_healthy=false"), "got: {health}");
    assert!(health.contains("storage_faults=0i"), "got: {health}");
}

#[test]
fn the_health_line_counts_unreadable_and_damaged_records() {
    let mut dto = populated();
    dto.system_health.storage_records = vec![
        StorageRecordDto {
            record: "pump_ovr".into(),
            state: RecordFault::Unreadable,
        },
        StorageRecordDto {
            record: "cal_rec".into(),
            state: RecordFault::Damaged,
        },
    ];
    let encoded = encode(&dto).expect("encodes");
    let health = encoded
        .lines()
        .find(|line| line.starts_with("aquarium_health "))
        .unwrap();
    assert!(health.contains("storage_faults=2i"), "got: {health}");
}

#[test]
fn the_expander_state_rides_on_the_health_line() {
    for (state, ready) in [
        (ExpanderState::Ready, true),
        (ExpanderState::Unreachable, false),
        (ExpanderState::Rejected, false),
    ] {
        let mut dto = populated();
        dto.water_level.expander = Some(ExpanderStatus { state, restores: 4 });

        let encoded = encode(&dto).expect("encodes");
        let health = encoded
            .lines()
            .find(|line| line.starts_with("aquarium_health "))
            .expect("a health line");

        assert!(
            health.contains(&format!("expander_ready={ready}")),
            "got: {health}"
        );
        assert!(health.contains("expander_restores=4i"), "got: {health}");
    }
}

#[test]
fn no_expander_fields_without_an_expander_state() {
    let mut dto = populated();
    dto.water_level.expander = None;

    let encoded = encode(&dto).expect("encodes");
    let health = encoded
        .lines()
        .find(|line| line.starts_with("aquarium_health "))
        .expect("a health line");

    assert!(!health.contains("expander_"), "got: {health}");
}

#[test]
fn every_system_mode_has_a_name() {
    for (mode, expected) in [
        (SystemMode::Normal, "normal"),
        (SystemMode::Maintenance, "maintenance"),
        (SystemMode::EmergencyLockout, "emergency_lockout"),
    ] {
        assert_eq!(mode_name(&mode), expected);
    }
}

#[test]
fn a_tds_reading_becomes_its_own_measurement() {
    let mut snapshot = TankTelemetryDto::empty();
    snapshot.timestamp_epoch_s = 1_750_000_000;
    snapshot.tds.ppm = Some(412.5);
    snapshot.tds.ec_us_cm = Some(825.0);

    let body = encode(&snapshot).expect("a timestamped snapshot encodes");

    assert!(
        body.contains("aquarium_tds ppm=412.5,ec=825 1750000000"),
        "got: {body}"
    );
}

#[test]
fn a_snapshot_without_a_tds_reading_emits_no_tds_measurement() {
    let mut snapshot = TankTelemetryDto::empty();
    snapshot.timestamp_epoch_s = 1_750_000_000;

    let body = encode(&snapshot).expect("a timestamped snapshot encodes");

    assert!(!body.contains("aquarium_tds"), "got: {body}");
}

#[test]
fn the_pump_state_is_its_own_measurement() {
    let mut dto = populated();
    dto.pumps = PumpsTelemetry {
        return_pump: true,
        return_confirmed: true,
        uv: true,
        makeup: false,
        drain: true,
        operation_kind: Some(OperationKind::WaterChange),
        operation_state: OperationState::Draining,
        circulation_starved: false,
        level_sensors_suspect: false,
        return_held_after_drain: false,
        invalidation_pending: false,
        supervision: Supervision::Active,
        refill_pending: true,
        system_drained: false,
    };

    let encoded = encode(&dto).expect("encodes");

    assert!(
        encoded.contains(
            "aquarium_pumps pump_return=true,uv=true,pump_makeup=false,pump_drain=true,water_change_phase=1i,top_off=false,circulation_starved=false,level_sensors_suspect=false,return_held_after_drain=false,invalidation_pending=false,supervision=\"active\",refill_pending=true 1750000000"
        ),
        "got: {encoded}"
    );
}

#[test]
fn a_top_off_is_flagged_without_a_water_change_phase() {
    let mut dto = populated();
    dto.pumps.makeup = true;
    dto.pumps.operation_kind = Some(OperationKind::TopOff);
    dto.pumps.operation_state = OperationState::Refilling;

    let encoded = encode(&dto).expect("encodes");

    assert!(
        encoded.contains("water_change_phase=0i,top_off=true"),
        "got: {encoded}"
    );
}

#[test]
fn every_water_change_state_has_a_phase_number() {
    for (state, number) in [
        (OperationState::Idle, 0),
        (OperationState::Draining, 1),
        (OperationState::Settling, 2),
        (OperationState::Refilling, 3),
        (OperationState::Resuming, 4),
        (OperationState::Suspended, 5),
    ] {
        let mut dto = populated();
        dto.pumps.operation_kind = Some(OperationKind::WaterChange);
        dto.pumps.operation_state = state;

        let encoded = encode(&dto).expect("encodes");
        assert!(
            encoded.contains(&format!("water_change_phase={number}i")),
            "{state:?}: {encoded}"
        );
    }
}

fn finished_water_change() -> OperationEvent {
    OperationEvent {
        record: OperationRecord {
            kind: OperationKind::WaterChange,
            started_at: Some(1_750_000_000),
            drain_ran_s: 300,
            settle_ran_s: 30,
            refill_ran_s: 280,
            result: OperationResult::Overflow,
            resumed: true,
            finished_at: Some(1_750_000_610),
            follow_up: false,
        },
        finished_at: Some(1_750_000_610),
        drained_l: Some(50.0),
        refilled_l: None,
    }
}

#[test]
fn a_finished_operation_becomes_a_tagged_point() {
    assert_eq!(
        encode_operation(&finished_water_change()).as_deref(),
        Some(
            "aquarium_pump_operation,kind=water_change,result=overflow drain_ran_s=300i,settle_ran_s=30i,refill_ran_s=280i,drained_l=50,resumed=true,follow_up=false 1750000610"
        )
    );
}

#[test]
fn an_operation_without_a_finish_time_is_not_exported() {
    let mut event = finished_water_change();
    event.finished_at = None;

    assert_eq!(encode_operation(&event), None);
}

#[test]
fn a_refill_stopped_by_a_full_sump_is_tagged() {
    let mut event = finished_water_change();
    event.record.result = OperationResult::SumpFull;

    let encoded = encode_operation(&event).expect("encodes");
    assert!(encoded.contains(",result=sump_full "), "{encoded}");
}

#[test]
fn a_refill_timeout_is_tagged() {
    let mut event = finished_water_change();
    event.record.result = OperationResult::RefillTimeout;

    let encoded = encode_operation(&event).expect("encodes");
    assert!(encoded.contains(",result=refill_timeout "), "{encoded}");
}

#[test]
fn a_drain_timeout_is_tagged() {
    let mut event = finished_water_change();
    event.record.result = OperationResult::DrainTimeout;

    let encoded = encode_operation(&event).expect("encodes");
    assert!(encoded.contains(",result=drain_timeout "), "{encoded}");
}

#[test]
fn starved_circulation_is_a_pump_field() {
    let mut dto = populated();
    dto.pumps.circulation_starved = true;

    let encoded = encode(&dto).expect("encodes");
    assert!(encoded.contains(",circulation_starved=true,"), "{encoded}");
}

#[test]
fn a_suspect_level_sensor_harness_is_a_pump_field() {
    let mut dto = populated();
    dto.pumps.level_sensors_suspect = true;

    let encoded = encode(&dto).expect("encodes");
    assert!(
        encoded.contains(",level_sensors_suspect=true,"),
        "{encoded}"
    );
}

#[test]
fn the_return_hold_and_a_pending_invalidation_are_pump_fields() {
    let mut dto = populated();
    dto.pumps.return_held_after_drain = true;
    dto.pumps.invalidation_pending = true;

    let encoded = encode(&dto).expect("encodes");
    assert!(
        encoded.contains(",return_held_after_drain=true,invalidation_pending=true,"),
        "{encoded}"
    );
}

#[test]
fn every_supervision_state_has_a_name() {
    for (supervision, name) in [
        (Supervision::Active, "active"),
        (Supervision::Unavailable, "unavailable"),
        (Supervision::Off, "off"),
    ] {
        let mut dto = populated();
        dto.pumps.supervision = supervision;
        let encoded = encode(&dto).expect("encodes");
        assert!(
            encoded.contains(&format!(",supervision=\"{name}\",refill_pending=false ")),
            "{encoded}"
        );
    }
}

#[test]
fn unavailable_water_levels_write_no_sensor_lines_and_no_level_based_ato_fields() {
    let mut dto = populated();
    dto.water_level.available = false;
    dto.ato.pump_active = true;

    let encoded = encode(&dto).expect("encodes");

    assert!(!encoded.contains("aquarium_water_level"), "{encoded}");
    assert!(
        encoded.contains("aquarium_ato pump_active=true,last_fill_ms=0i "),
        "{encoded}"
    );
}

#[test]
fn an_unavailable_sump_light_is_left_out_of_the_lighting_line() {
    let mut dto = populated();
    dto.sump_light = SumpLightStatus::UNAVAILABLE;

    let encoded = encode(&dto).expect("encodes");

    assert!(
        encoded.contains(
            "aquarium_lighting profile=\"daylight\",red_pct=5i,green_pct=10i,blue_pct=25i,white_pct=60i,override=false 1750000000"
        ),
        "got: {encoded}"
    );
}

#[test]
fn the_sump_light_is_written_while_the_main_lighting_is_unavailable() {
    let mut dto = populated();
    dto.lighting = LightingMetricsDto::UNAVAILABLE;
    dto.sump_light = SumpLightStatus {
        on: true,
        expires_in_s: Some(600),
        available: true,
    };

    let encoded = encode(&dto).expect("encodes");

    assert!(
        encoded.contains("aquarium_lighting sump_light=true 1750000000"),
        "got: {encoded}"
    );
}

#[test]
fn unavailable_lighting_and_sump_light_write_no_lighting_line() {
    let mut dto = populated();
    dto.lighting = LightingMetricsDto::UNAVAILABLE;
    dto.sump_light = SumpLightStatus::UNAVAILABLE;

    let encoded = encode(&dto).expect("encodes");

    assert!(!encoded.contains("aquarium_lighting"), "{encoded}");
}

#[test]
fn an_incomplete_refill_is_tagged() {
    let mut event = finished_water_change();
    event.record.result = OperationResult::Incomplete;

    let encoded = encode_operation(&event).expect("encodes");
    assert!(encoded.contains(",result=incomplete "), "{encoded}");
}

#[test]
fn the_reservoir_line_carries_channels_phase_and_flags() {
    let mut dto = populated();
    dto.reservoir = ReservoirTelemetry {
        ro_valve: true,
        booster: true,
        phase: FillPhase::Dosing,
        tds_ppm: Some(148.5),
        fault: Some(FillFault::Overtime),
        ..ReservoirTelemetry::UNAVAILABLE
    };

    let encoded = encode(&dto).expect("encodes");
    let line = encoded
        .lines()
        .find(|line| line.starts_with("aquarium_reservoir "))
        .expect("a reservoir line");

    for field in [
        "ro_valve=true",
        "booster=true",
        "tap_valve=false",
        "mixer=false",
        "fill_phase=4i",
        "fault=true",
        "auto_latched=false",
    ] {
        assert!(line.contains(field), "missing {field} in: {line}");
    }
}

#[test]
fn a_finished_fill_is_tagged_with_its_result_and_trigger() {
    let event = FillEvent {
        record: FillRecord {
            trigger: FillTrigger::Auto,
            started_at: Some(1_750_000_000),
            finished_at: Some(1_750_003_600),
            result: FillResult::Overtime,
            final_tds_ppm: None,
            ro_s: 3000,
            tap_s: 40,
            mix_s: 600,
            ro_pulses: 12,
            tap_pulses: 8,
            duration_s: 3600,
        },
        ro_l: Some(50.0),
        tap_l: None,
    };

    let encoded = encode_fill(&event).expect("encodes");
    assert!(
        encoded.starts_with("aquarium_reservoir_fill,result=overtime,trigger=auto "),
        "{encoded}"
    );
    assert!(encoded.contains("ro_s=3000i"), "{encoded}");
    assert!(encoded.ends_with(" 1750003600"), "{encoded}");
}

#[test]
fn a_fill_finished_before_clock_sync_is_not_exported() {
    let mut event = FillEvent {
        record: FillRecord::interrupted(RunningMarker {
            trigger: FillTrigger::Manual,
            started_at: None,
        }),
        ro_l: None,
        tap_l: None,
    };
    event.record.finished_at = None;
    assert_eq!(encode_fill(&event), None);
}

mod co2;
