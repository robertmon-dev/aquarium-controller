use super::{blocker, dependent, DebugBlocker, DebugConditions, Running};
use crate::domain::debug::DebugOutput;
use crate::domain::floats::FloatConditions;
use crate::domain::flood::FloodProbes;
use crate::domain::heater::HeaterId;
use crate::domain::lighting::RgbwChannel;
use crate::domain::pump::PumpId;
use crate::domain::reservoir::ReservoirChannel;
use crate::domain::water::{WaterLevelRole, WaterLevelSnapshot, WaterLevelState};

const RETURN: DebugOutput = DebugOutput::Pump(PumpId::Return);
const UV: DebugOutput = DebugOutput::Pump(PumpId::Uv);
const MAKEUP: DebugOutput = DebugOutput::Pump(PumpId::Makeup);
const DRAIN: DebugOutput = DebugOutput::Pump(PumpId::Drain);
const RO_VALVE: DebugOutput = DebugOutput::Reservoir(ReservoirChannel::RoValve);
const BOOSTER: DebugOutput = DebugOutput::Reservoir(ReservoirChannel::Booster);
const TAP_VALVE: DebugOutput = DebugOutput::Reservoir(ReservoirChannel::TapValve);
const MIXER: DebugOutput = DebugOutput::Reservoir(ReservoirChannel::Mixer);
const TANK_HEATER: DebugOutput = DebugOutput::Heater(HeaterId::Tank);
const SUMP_HEATER: DebugOutput = DebugOutput::Heater(HeaterId::Sump);
const CO2: DebugOutput = DebugOutput::Co2;

const ALL_RUNNING: Running = Running {
    return_pump: true,
    ro_valve: true,
};

fn snapshot(wet: &[WaterLevelRole]) -> WaterLevelSnapshot {
    let mut snapshot = WaterLevelSnapshot::dry();
    for role in wet {
        snapshot.sensors[role.index()].state = WaterLevelState::Wet;
    }
    snapshot
}

fn safe() -> DebugConditions {
    DebugConditions {
        flood: Some(FloodProbes {
            reservoir: false,
            sump: false,
        }),
        levels: Some(snapshot(&[
            WaterLevelRole::SumpPump,
            WaterLevelRole::SumpReserve,
        ])),
        floats: FloatConditions::default(),
        tank_celsius: Some(25.0),
        sump_celsius: Some(25.5),
        cutoff_celsius: 30.0,
        ph: Some(7.0),
        ph_floor: 6.4,
        system_drained: false,
    }
}

fn with_floats(floats: FloatConditions) -> DebugConditions {
    DebugConditions { floats, ..safe() }
}

fn with_wet(wet: &[WaterLevelRole]) -> DebugConditions {
    DebugConditions {
        levels: Some(snapshot(wet)),
        ..safe()
    }
}

#[test]
fn safe_conditions_block_nothing() {
    for output in DebugOutput::ALL {
        assert_eq!(blocker(output, &safe(), ALL_RUNNING), None, "{output:?}");
    }
}

#[test]
fn a_leak_blocks_every_relay_and_ssr_but_not_the_lights() {
    let conditions = DebugConditions {
        flood: Some(FloodProbes {
            reservoir: false,
            sump: true,
        }),
        ..safe()
    };

    for output in DebugOutput::ALL {
        let expected = (!output.is_light()).then_some(DebugBlocker::Leak);
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            expected,
            "{output:?}"
        );
    }
}

#[test]
fn no_flood_sensor_is_not_a_leak() {
    let conditions = DebugConditions {
        flood: None,
        ..safe()
    };

    assert_eq!(blocker(RETURN, &conditions, ALL_RUNNING), None);
}

#[test]
fn a_dry_pump_chamber_blocks_the_return_pump() {
    let conditions = with_wet(&[WaterLevelRole::SumpReserve]);

    assert_eq!(
        blocker(RETURN, &conditions, ALL_RUNNING),
        Some(DebugBlocker::SumpLow)
    );
}

#[test]
fn the_uv_lamp_needs_the_return_pump_running() {
    let stopped = Running {
        return_pump: false,
        ro_valve: true,
    };

    assert_eq!(blocker(UV, &safe(), stopped), Some(DebugBlocker::ReturnOff));
    assert_eq!(blocker(UV, &safe(), ALL_RUNNING), None);
}

#[test]
fn makeup_is_blocked_by_an_empty_reserve_an_overflow_or_a_full_sump() {
    let cases = [
        (vec![WaterLevelRole::SumpPump], DebugBlocker::ReservoirEmpty),
        (
            vec![
                WaterLevelRole::SumpPump,
                WaterLevelRole::SumpReserve,
                WaterLevelRole::MainTank,
            ],
            DebugBlocker::TankOverflow,
        ),
        (
            vec![
                WaterLevelRole::SumpPump,
                WaterLevelRole::SumpReserve,
                WaterLevelRole::SumpReturnLevel,
            ],
            DebugBlocker::SumpFull,
        ),
        (
            vec![
                WaterLevelRole::SumpPump,
                WaterLevelRole::SumpReserve,
                WaterLevelRole::SumpMechanical,
            ],
            DebugBlocker::SumpHigh,
        ),
    ];

    for (wet, expected) in cases {
        assert_eq!(
            blocker(MAKEUP, &with_wet(&wet), ALL_RUNNING),
            Some(expected),
            "{wet:?}"
        );
    }
}

#[test]
fn drain_needs_only_level_data() {
    assert_eq!(blocker(DRAIN, &with_wet(&[]), ALL_RUNNING), None);
}

#[test]
fn missing_level_data_blocks_every_level_dependent_output() {
    let conditions = DebugConditions {
        levels: None,
        ..safe()
    };

    for output in [RETURN, MAKEUP, DRAIN, RO_VALVE, BOOSTER, TAP_VALVE, MIXER] {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            Some(DebugBlocker::LevelsUnavailable),
            "{output:?}"
        );
    }
    assert_eq!(blocker(UV, &conditions, ALL_RUNNING), None);
    assert_eq!(blocker(TANK_HEATER, &conditions, ALL_RUNNING), None);
    assert_eq!(blocker(CO2, &conditions, ALL_RUNNING), None);
}

#[test]
fn a_faulty_pump_chamber_sensor_counts_as_dry() {
    let mut conditions = safe();
    conditions.levels.as_mut().unwrap().sensors[WaterLevelRole::SumpPump.index()].faulty = true;

    assert_eq!(
        blocker(RETURN, &conditions, ALL_RUNNING),
        Some(DebugBlocker::SumpLow)
    );
}

fn with_faulty(role: WaterLevelRole) -> DebugConditions {
    let mut conditions = safe();
    conditions.levels.as_mut().unwrap().sensors[role.index()].faulty = true;
    conditions
}

#[test]
fn a_faulty_reservoir_full_sensor_blocks_both_inlets_and_the_booster() {
    let conditions = with_faulty(WaterLevelRole::ReservoirFull);

    for output in [RO_VALVE, TAP_VALVE, BOOSTER] {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            Some(DebugBlocker::ReservoirFull),
            "{output:?}"
        );
    }
}

#[test]
fn a_faulty_reserve_sensor_counts_as_empty() {
    let conditions = with_faulty(WaterLevelRole::SumpReserve);

    for output in [MIXER, MAKEUP] {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            Some(DebugBlocker::ReservoirEmpty),
            "{output:?}"
        );
    }
}

#[test]
fn a_faulty_return_level_sensor_counts_as_a_full_sump() {
    assert_eq!(
        blocker(
            MAKEUP,
            &with_faulty(WaterLevelRole::SumpReturnLevel),
            ALL_RUNNING
        ),
        Some(DebugBlocker::SumpFull)
    );
}

#[test]
fn a_faulty_main_tank_sensor_counts_as_an_overflow() {
    assert_eq!(
        blocker(MAKEUP, &with_faulty(WaterLevelRole::MainTank), ALL_RUNNING),
        Some(DebugBlocker::TankOverflow)
    );
}

#[test]
fn a_full_barrel_blocks_both_inlets_and_the_booster() {
    let conditions = with_wet(&[
        WaterLevelRole::SumpPump,
        WaterLevelRole::SumpReserve,
        WaterLevelRole::ReservoirReady,
        WaterLevelRole::ReservoirFull,
    ]);

    for output in [RO_VALVE, TAP_VALVE, BOOSTER] {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            Some(DebugBlocker::ReservoirFull),
            "{output:?}"
        );
    }
}

#[test]
fn the_booster_needs_the_ro_valve_open() {
    let closed = Running {
        return_pump: true,
        ro_valve: false,
    };

    assert_eq!(
        blocker(BOOSTER, &safe(), closed),
        Some(DebugBlocker::RoValveClosed)
    );
}

#[test]
fn the_mixer_needs_water_in_the_reserve() {
    let conditions = with_wet(&[WaterLevelRole::SumpPump]);

    assert_eq!(
        blocker(MIXER, &conditions, ALL_RUNNING),
        Some(DebugBlocker::ReservoirEmpty)
    );
}

#[test]
fn a_heater_needs_its_own_probe_reading() {
    let conditions = DebugConditions {
        sump_celsius: None,
        ..safe()
    };

    assert_eq!(blocker(TANK_HEATER, &conditions, ALL_RUNNING), None);
    assert_eq!(
        blocker(SUMP_HEATER, &conditions, ALL_RUNNING),
        Some(DebugBlocker::TemperatureUnavailable)
    );
}

#[test]
fn either_probe_at_the_cutoff_blocks_both_heaters() {
    let conditions = DebugConditions {
        tank_celsius: Some(30.0),
        ..safe()
    };

    for heater in [TANK_HEATER, SUMP_HEATER] {
        assert_eq!(
            blocker(heater, &conditions, ALL_RUNNING),
            Some(DebugBlocker::OverCutoff),
            "{heater:?}"
        );
    }
}

#[test]
fn a_tripped_sump_min_float_blocks_circulation_drain_and_the_sump_heater() {
    let conditions = with_floats(FloatConditions {
        sump_min: true,
        ..FloatConditions::default()
    });

    for output in [RETURN, UV, DRAIN, SUMP_HEATER] {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            Some(DebugBlocker::FloatSumpMin),
            "{output:?}"
        );
    }
    assert_eq!(blocker(MAKEUP, &conditions, ALL_RUNNING), None);
    assert_eq!(blocker(TANK_HEATER, &conditions, ALL_RUNNING), None);
}

#[test]
fn a_tripped_sump_max_or_reservoir_min_float_blocks_makeup() {
    let cases = [
        (
            FloatConditions {
                sump_max: true,
                ..FloatConditions::default()
            },
            DebugBlocker::FloatSumpMax,
        ),
        (
            FloatConditions {
                reservoir_min: true,
                ..FloatConditions::default()
            },
            DebugBlocker::FloatReservoirMin,
        ),
    ];

    for (floats, expected) in cases {
        assert_eq!(
            blocker(MAKEUP, &with_floats(floats), ALL_RUNNING),
            Some(expected)
        );
    }
}

#[test]
fn a_tripped_reservoir_min_float_blocks_the_mixer() {
    let conditions = with_floats(FloatConditions {
        reservoir_min: true,
        ..FloatConditions::default()
    });

    assert_eq!(
        blocker(MIXER, &conditions, ALL_RUNNING),
        Some(DebugBlocker::FloatReservoirMin)
    );
}

#[test]
fn a_tripped_reservoir_max_float_blocks_both_inlets_and_the_booster() {
    let conditions = with_floats(FloatConditions {
        reservoir_max: true,
        ..FloatConditions::default()
    });

    for output in [RO_VALVE, TAP_VALVE, BOOSTER] {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            Some(DebugBlocker::FloatReservoirMax),
            "{output:?}"
        );
    }
}

#[test]
fn floats_block_without_level_data_and_before_level_reasons() {
    let conditions = DebugConditions {
        levels: None,
        floats: FloatConditions {
            sump_min: true,
            ..FloatConditions::default()
        },
        ..safe()
    };

    assert_eq!(
        blocker(RETURN, &conditions, ALL_RUNNING),
        Some(DebugBlocker::FloatSumpMin)
    );
}

#[test]
fn unavailable_floats_block_nothing() {
    let conditions = with_floats(FloatConditions {
        unavailable: true,
        ..FloatConditions::default()
    });

    for output in DebugOutput::ALL {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            None,
            "{output:?}"
        );
    }
}

#[test]
fn a_leak_wins_over_a_float() {
    let conditions = DebugConditions {
        flood: Some(FloodProbes {
            reservoir: true,
            sump: false,
        }),
        floats: FloatConditions {
            sump_min: true,
            ..FloatConditions::default()
        },
        ..safe()
    };

    assert_eq!(
        blocker(RETURN, &conditions, ALL_RUNNING),
        Some(DebugBlocker::Leak)
    );
}

#[test]
fn lights_are_never_blocked() {
    let conditions = DebugConditions::unknown();

    for output in [
        DebugOutput::Rgbw(RgbwChannel::White),
        DebugOutput::SumpLight,
    ] {
        assert_eq!(blocker(output, &conditions, Running::default()), None);
    }
}

#[test]
fn unknown_conditions_block_levels_and_heaters() {
    let conditions = DebugConditions::unknown();

    assert_eq!(
        blocker(RETURN, &conditions, Running::default()),
        Some(DebugBlocker::LevelsUnavailable)
    );
    assert_eq!(
        blocker(TANK_HEATER, &conditions, Running::default()),
        Some(DebugBlocker::TemperatureUnavailable)
    );
    assert_eq!(
        blocker(CO2, &conditions, Running::default()),
        Some(DebugBlocker::PhUnavailable)
    );
}

#[test]
fn co2_needs_a_fresh_ph_reading() {
    let conditions = DebugConditions { ph: None, ..safe() };

    assert_eq!(
        blocker(CO2, &conditions, ALL_RUNNING),
        Some(DebugBlocker::PhUnavailable)
    );
}

#[test]
fn co2_is_blocked_below_the_ph_floor_but_not_at_it() {
    let low = DebugConditions {
        ph: Some(6.3),
        ..safe()
    };
    let at_floor = DebugConditions {
        ph: Some(6.4),
        ..safe()
    };

    assert_eq!(blocker(CO2, &low, ALL_RUNNING), Some(DebugBlocker::PhLow));
    assert_eq!(blocker(CO2, &at_floor, ALL_RUNNING), None);
}

#[test]
fn co2_needs_the_return_pump_running() {
    let stopped = Running {
        return_pump: false,
        ro_valve: true,
    };

    assert_eq!(
        blocker(CO2, &safe(), stopped),
        Some(DebugBlocker::ReturnOff)
    );
    assert_eq!(blocker(CO2, &safe(), ALL_RUNNING), None);
}

#[test]
fn co2_reports_the_ph_before_a_stopped_return_pump() {
    let low = DebugConditions {
        ph: Some(6.0),
        ..safe()
    };

    assert_eq!(
        blocker(CO2, &low, Running::default()),
        Some(DebugBlocker::PhLow)
    );
}

#[test]
fn closing_the_ro_valve_or_stopping_return_has_dependents() {
    assert_eq!(dependent(RO_VALVE), [BOOSTER]);
    assert_eq!(dependent(RETURN), [UV, CO2]);
    assert!(dependent(MIXER).is_empty());
}

#[test]
fn blocker_names_match_the_json() {
    for blocker in [
        DebugBlocker::Leak,
        DebugBlocker::SumpLow,
        DebugBlocker::ReturnOff,
        DebugBlocker::ReservoirEmpty,
        DebugBlocker::TankOverflow,
        DebugBlocker::SumpFull,
        DebugBlocker::SumpHigh,
        DebugBlocker::ReservoirFull,
        DebugBlocker::RoValveClosed,
        DebugBlocker::LevelsUnavailable,
        DebugBlocker::TemperatureUnavailable,
        DebugBlocker::OverCutoff,
        DebugBlocker::PhLow,
        DebugBlocker::PhUnavailable,
        DebugBlocker::FloatSumpMin,
        DebugBlocker::FloatSumpMax,
        DebugBlocker::FloatReservoirMin,
        DebugBlocker::FloatReservoirMax,
    ] {
        assert_eq!(serde_json::to_value(blocker).unwrap(), blocker.name());
    }
}

#[test]
fn a_non_finite_heater_reading_is_unavailable() {
    for reading in [f32::NAN, f32::INFINITY] {
        let conditions = DebugConditions {
            tank_celsius: Some(reading),
            ..safe()
        };

        assert_eq!(
            blocker(TANK_HEATER, &conditions, ALL_RUNNING),
            Some(DebugBlocker::TemperatureUnavailable),
            "{reading}"
        );
    }
}

#[test]
fn a_non_finite_probe_does_not_cut_off_the_other_heater() {
    let conditions = DebugConditions {
        tank_celsius: Some(f32::INFINITY),
        ..safe()
    };

    assert_eq!(blocker(SUMP_HEATER, &conditions, ALL_RUNNING), None);
}

#[test]
fn a_nan_cutoff_blocks_both_heaters() {
    let conditions = DebugConditions {
        cutoff_celsius: f32::NAN,
        ..safe()
    };

    for heater in [TANK_HEATER, SUMP_HEATER] {
        assert_eq!(
            blocker(heater, &conditions, ALL_RUNNING),
            Some(DebugBlocker::OverCutoff),
            "{heater:?}"
        );
    }
}

#[test]
fn a_non_finite_ph_reading_is_unavailable() {
    for reading in [f32::NAN, f32::INFINITY] {
        let conditions = DebugConditions {
            ph: Some(reading),
            ..safe()
        };

        assert_eq!(
            blocker(CO2, &conditions, ALL_RUNNING),
            Some(DebugBlocker::PhUnavailable),
            "{reading}"
        );
    }
}

#[test]
fn a_float_reason_wins_over_a_real_level_reason() {
    let barrel_full = DebugConditions {
        levels: with_wet(&[
            WaterLevelRole::SumpPump,
            WaterLevelRole::SumpReserve,
            WaterLevelRole::ReservoirReady,
            WaterLevelRole::ReservoirFull,
        ])
        .levels,
        floats: FloatConditions {
            reservoir_max: true,
            ..FloatConditions::default()
        },
        ..safe()
    };
    let sump_full = DebugConditions {
        levels: with_wet(&[
            WaterLevelRole::SumpPump,
            WaterLevelRole::SumpReserve,
            WaterLevelRole::SumpReturnLevel,
        ])
        .levels,
        floats: FloatConditions {
            sump_max: true,
            ..FloatConditions::default()
        },
        ..safe()
    };

    assert_eq!(
        blocker(RO_VALVE, &barrel_full, ALL_RUNNING),
        Some(DebugBlocker::FloatReservoirMax)
    );
    assert_eq!(
        blocker(MAKEUP, &sump_full, ALL_RUNNING),
        Some(DebugBlocker::FloatSumpMax)
    );
}

#[test]
fn every_float_tripped_blocks_each_guarded_output_by_its_own_float() {
    let conditions = with_floats(FloatConditions {
        unavailable: false,
        sump_min: true,
        sump_max: true,
        reservoir_min: true,
        reservoir_max: true,
    });

    let expected = [
        (RETURN, Some(DebugBlocker::FloatSumpMin)),
        (UV, Some(DebugBlocker::FloatSumpMin)),
        (DRAIN, Some(DebugBlocker::FloatSumpMin)),
        (SUMP_HEATER, Some(DebugBlocker::FloatSumpMin)),
        (MAKEUP, Some(DebugBlocker::FloatSumpMax)),
        (RO_VALVE, Some(DebugBlocker::FloatReservoirMax)),
        (TAP_VALVE, Some(DebugBlocker::FloatReservoirMax)),
        (BOOSTER, Some(DebugBlocker::FloatReservoirMax)),
        (MIXER, Some(DebugBlocker::FloatReservoirMin)),
        (TANK_HEATER, None),
        (CO2, None),
        (DebugOutput::Rgbw(RgbwChannel::Red), None),
        (DebugOutput::SumpLight, None),
    ];

    for (output, reason) in expected {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            reason,
            "{output:?}"
        );
    }
}

#[test]
fn system_drained_blocks_heaters_co2_return_and_uv_only() {
    let conditions = DebugConditions {
        system_drained: true,
        ..safe()
    };

    for output in [TANK_HEATER, SUMP_HEATER, RETURN, UV, DebugOutput::Co2] {
        assert_eq!(
            blocker(output, &conditions, ALL_RUNNING),
            Some(DebugBlocker::SystemDrained)
        );
    }
    assert_eq!(blocker(MAKEUP, &conditions, ALL_RUNNING), None);
    assert_eq!(DebugBlocker::SystemDrained.name(), "system_drained");
    assert!(DebugConditions::unknown().system_drained);
}
