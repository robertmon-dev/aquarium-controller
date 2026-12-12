use crate::domain::co2::{blocker, plausible_ph, Co2Conditions, Co2Lockout, Co2Reason};
use crate::domain::flood::FloodProbes;
use crate::domain::metrics::{TankTelemetryDto, WaterLevelEntryDto, WaterLevelMetricsDto};
use crate::domain::pump::{OperationState, Supervision};

const PH: Option<f32> = Some(6.8);
const DRY: FloodProbes = FloodProbes {
    reservoir: false,
    sump: false,
};

fn running() -> TankTelemetryDto {
    let mut snapshot = TankTelemetryDto::empty();
    snapshot.pumps.return_pump = true;
    snapshot.pumps.return_confirmed = true;
    snapshot.pumps.supervision = Supervision::Active;
    snapshot.water_level = WaterLevelMetricsDto {
        sensors_healthy: true,
        available: true,
        ..WaterLevelMetricsDto::UNAVAILABLE
    };
    snapshot.flood.probes = Some(DRY);
    snapshot
}

fn conditions(snapshot: &TankTelemetryDto) -> Co2Conditions {
    Co2Conditions::from_snapshot(snapshot, PH, true)
}

#[test]
fn a_quiet_running_tank_maps_to_clear_conditions() {
    assert_eq!(
        conditions(&running()),
        Co2Conditions {
            ph: PH,
            pumps_supervised: true,
            return_on: true,
            drain_on: false,
            makeup_on: false,
            operation_active: false,
            tank_overflow: false,
            circulation_starved: false,
            leak: false,
            flood_known: true,
            snapshot_fresh: true,
            system_drained: false,
        }
    );
}

#[test]
fn ph_and_freshness_come_from_the_caller() {
    let mapped = Co2Conditions::from_snapshot(&running(), None, false);

    assert_eq!(mapped.ph, None);
    assert!(!mapped.snapshot_fresh);
}

#[test]
fn an_off_scale_or_non_finite_ph_counts_as_missing_and_blocks() {
    for reading in [
        99.0,
        -1.0,
        14.01,
        -0.01,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        let mapped = Co2Conditions::from_snapshot(&running(), Some(reading), true);

        assert_eq!(plausible_ph(reading), None, "kept {reading}");
        assert_eq!(mapped.ph, None, "kept {reading}");
        assert_eq!(
            blocker(&Co2Lockout::default(), &mapped),
            Some(Co2Reason::PhUnavailable),
            "{reading}"
        );
    }
}

#[test]
fn a_ph_on_the_scale_is_kept() {
    for reading in [0.0, 6.8, 14.0] {
        let mapped = Co2Conditions::from_snapshot(&running(), Some(reading), true);

        assert_eq!(plausible_ph(reading), Some(reading));
        assert_eq!(mapped.ph, Some(reading));
        assert_eq!(blocker(&Co2Lockout::default(), &mapped), None, "{reading}");
    }
}

#[test]
fn the_return_pump_flag_is_copied() {
    let mut snapshot = running();
    snapshot.pumps.return_pump = false;

    assert!(!conditions(&snapshot).return_on);
}

#[test]
fn an_unconfirmed_return_pump_counts_as_off() {
    let mut snapshot = running();
    snapshot.pumps.return_confirmed = false;

    let mapped = conditions(&snapshot);

    assert!(!mapped.return_on);
    assert_eq!(
        blocker(&Co2Lockout::default(), &mapped),
        Some(Co2Reason::ReturnOff)
    );
}

#[test]
fn only_active_supervision_counts_as_supervised_pumps() {
    for (supervision, supervised) in [
        (Supervision::Active, true),
        (Supervision::Unavailable, false),
        (Supervision::Off, false),
    ] {
        let mut snapshot = running();
        snapshot.pumps.supervision = supervision;
        assert_eq!(
            conditions(&snapshot).pumps_supervised,
            supervised,
            "{supervision:?}"
        );
    }
}

#[test]
fn drain_and_makeup_are_copied() {
    let mut snapshot = running();
    snapshot.pumps.drain = true;
    snapshot.pumps.makeup = true;

    let mapped = conditions(&snapshot);

    assert!(mapped.drain_on);
    assert!(mapped.makeup_on);
}

#[test]
fn every_state_but_idle_means_an_operation_is_active() {
    for state in [
        OperationState::Draining,
        OperationState::Settling,
        OperationState::Refilling,
        OperationState::Resuming,
        OperationState::Suspended,
    ] {
        let mut snapshot = running();
        snapshot.pumps.operation_state = state;
        assert!(conditions(&snapshot).operation_active, "{state:?}");
    }

    assert!(!conditions(&running()).operation_active);
}

#[test]
fn a_wet_main_tank_probe_means_overflow() {
    let mut snapshot = running();
    snapshot.water_level.main_tank = WaterLevelEntryDto {
        wet: true,
        faulty: false,
    };

    assert!(conditions(&snapshot).tank_overflow);
}

#[test]
fn a_faulty_main_tank_probe_means_overflow() {
    let mut snapshot = running();
    snapshot.water_level.main_tank = WaterLevelEntryDto {
        wet: false,
        faulty: true,
    };

    assert!(conditions(&snapshot).tank_overflow);
}

#[test]
fn other_probes_do_not_mean_overflow() {
    let mut snapshot = running();
    snapshot.water_level.sump_mechanical = WaterLevelEntryDto {
        wet: true,
        faulty: true,
    };
    snapshot.water_level.reservoir_full = WaterLevelEntryDto {
        wet: true,
        faulty: true,
    };

    assert!(!conditions(&snapshot).tank_overflow);
}

#[test]
fn missing_level_sensors_do_not_block() {
    let mut snapshot = running();
    snapshot.water_level = WaterLevelMetricsDto {
        main_tank: WaterLevelEntryDto {
            wet: true,
            faulty: true,
        },
        ..WaterLevelMetricsDto::UNAVAILABLE
    };

    assert!(!conditions(&snapshot).tank_overflow);
}

#[test]
fn circulation_starvation_is_copied() {
    let mut snapshot = running();
    snapshot.pumps.circulation_starved = true;

    assert!(conditions(&snapshot).circulation_starved);
}

#[test]
fn a_detected_leak_is_a_leak() {
    let mut snapshot = running();
    snapshot.leak_detected = true;

    assert!(conditions(&snapshot).leak);
}

#[test]
fn a_latched_flood_is_a_leak_even_when_dry_now() {
    let mut snapshot = running();
    snapshot.flood.latched = true;

    assert!(conditions(&snapshot).leak);
}

#[test]
fn dry_flood_probes_are_known_and_do_not_block() {
    let mapped = conditions(&running());

    assert!(mapped.flood_known);
    assert_eq!(blocker(&Co2Lockout::default(), &mapped), None);
}

#[test]
fn missing_flood_probes_are_unknown_and_block() {
    let mut snapshot = running();
    snapshot.flood.probes = None;

    let mapped = conditions(&snapshot);

    assert!(!mapped.flood_known);
    assert_eq!(
        blocker(&Co2Lockout::default(), &mapped),
        Some(Co2Reason::FloodUnavailable)
    );
}

#[test]
fn wet_flood_probes_are_known_and_block_as_a_leak() {
    for probes in [
        FloodProbes {
            reservoir: true,
            sump: false,
        },
        FloodProbes {
            reservoir: false,
            sump: true,
        },
    ] {
        let mut snapshot = running();
        snapshot.flood.probes = Some(probes);
        snapshot.leak_detected = probes.wet();

        let mapped = conditions(&snapshot);

        assert!(mapped.flood_known, "{probes:?}");
        assert_eq!(
            blocker(&Co2Lockout::default(), &mapped),
            Some(Co2Reason::Leak),
            "{probes:?}"
        );
    }
}

#[test]
fn wet_flood_probes_are_a_leak_without_the_collector_flag() {
    for probes in [
        FloodProbes {
            reservoir: true,
            sump: false,
        },
        FloodProbes {
            reservoir: false,
            sump: true,
        },
    ] {
        let mut snapshot = running();
        snapshot.flood.probes = Some(probes);
        snapshot.leak_detected = false;
        snapshot.flood.latched = false;

        assert!(conditions(&snapshot).leak, "{probes:?}");
    }
}

#[test]
fn the_empty_snapshot_blocks_through_the_return_pump() {
    let mapped = conditions(&TankTelemetryDto::empty());

    assert!(!mapped.pumps_supervised);
    assert!(!mapped.return_on);
    assert!(!mapped.tank_overflow);
    assert!(!mapped.leak);
    assert!(!mapped.flood_known);
}
