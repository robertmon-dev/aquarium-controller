use tokio::time::Instant;

use super::{leaking, output, safe, service, snapshot};
use crate::domain::debug::{DebugBlocker, DebugConditions, DebugOutput, FULL_LEVEL};
use crate::domain::heater::HeaterId;
use crate::domain::lighting::RgbwChannel;
use crate::domain::pump::PumpId;
use crate::domain::reservoir::ReservoirChannel;
use crate::domain::water::WaterLevelRole;
use crate::ports::inbound::{DebugControl, DebugError};

const RETURN: DebugOutput = DebugOutput::Pump(PumpId::Return);
const UV: DebugOutput = DebugOutput::Pump(PumpId::Uv);
const RO_VALVE: DebugOutput = DebugOutput::Reservoir(ReservoirChannel::RoValve);
const BOOSTER: DebugOutput = DebugOutput::Reservoir(ReservoirChannel::Booster);
const TANK_HEATER: DebugOutput = DebugOutput::Heater(HeaterId::Tank);
const WHITE: DebugOutput = DebugOutput::Rgbw(RgbwChannel::White);
const CO2: DebugOutput = DebugOutput::Co2;

fn acidic() -> DebugConditions {
    DebugConditions {
        ph: Some(6.0),
        ..safe()
    }
}

fn dry_pump_chamber() -> DebugConditions {
    DebugConditions {
        levels: Some(snapshot(&[WaterLevelRole::SumpReserve])),
        ..safe()
    }
}

#[test]
fn switching_on_a_blocked_output_drives_nothing() {
    let (service, hardware) = service();
    service.observe(dry_pump_chamber());

    assert_eq!(
        service.set(RETURN, FULL_LEVEL, None),
        Err(DebugError::Blocked(DebugBlocker::SumpLow))
    );
    assert!(hardware.writes().is_empty());
}

#[test]
fn switching_off_is_never_blocked() {
    let (service, _) = service();
    service.observe(leaking());

    assert!(service.set(RETURN, 0, None).is_ok());
}

#[test]
fn the_state_lists_blocked_outputs() {
    let (service, _) = service();
    service.observe(dry_pump_chamber());

    let blocked = service.state().interlocks.blocked;

    assert!(blocked
        .iter()
        .any(|entry| entry.id == "return" && entry.reason == DebugBlocker::SumpLow));
}

#[tokio::test(start_paused = true)]
async fn a_blocker_appearing_mid_run_switches_the_output_off() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();

    service.observe(dry_pump_chamber());
    service.tick(Instant::now());

    assert!(!output(&service.state(), RETURN).on);
    assert_eq!(hardware.writes().last(), Some(&(RETURN, 0)));
}

#[tokio::test(start_paused = true)]
async fn a_leak_switches_every_relay_and_ssr_off_but_not_the_lights() {
    let (service, _) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.set(CO2, FULL_LEVEL, None).unwrap();
    service.set(TANK_HEATER, FULL_LEVEL, None).unwrap();
    service.set(WHITE, 30, None).unwrap();

    service.observe(leaking());
    service.tick(Instant::now());

    let state = service.state();
    assert!(!output(&state, RETURN).on);
    assert!(!output(&state, CO2).on);
    assert!(!output(&state, TANK_HEATER).on);
    assert!(output(&state, WHITE).on);
}

#[tokio::test(start_paused = true)]
async fn closing_the_ro_valve_switches_the_booster_off_first() {
    let (service, hardware) = service();
    service.set(RO_VALVE, FULL_LEVEL, None).unwrap();
    service.set(BOOSTER, FULL_LEVEL, None).unwrap();
    hardware.clear();

    service.set(RO_VALVE, 0, None).unwrap();

    assert_eq!(hardware.writes(), [(BOOSTER, 0), (RO_VALVE, 0)]);
}

#[tokio::test(start_paused = true)]
async fn stopping_the_return_pump_switches_the_uv_lamp_and_co2_off_first() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.set(UV, FULL_LEVEL, None).unwrap();
    service.set(CO2, FULL_LEVEL, None).unwrap();
    hardware.clear();

    service.set(RETURN, 0, None).unwrap();

    assert_eq!(hardware.writes(), [(UV, 0), (CO2, 0), (RETURN, 0)]);
}

#[tokio::test(start_paused = true)]
async fn co2_needs_the_return_pump_and_a_ph_above_the_floor() {
    let (service, hardware) = service();

    assert_eq!(
        service.set(CO2, FULL_LEVEL, None),
        Err(DebugError::Blocked(DebugBlocker::ReturnOff))
    );

    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.observe(acidic());

    assert_eq!(
        service.set(CO2, FULL_LEVEL, None),
        Err(DebugError::Blocked(DebugBlocker::PhLow))
    );
    assert_eq!(hardware.writes(), [(RETURN, FULL_LEVEL)]);
}

#[tokio::test(start_paused = true)]
async fn a_ph_drop_mid_run_closes_the_co2_valve_and_keeps_the_return_pump() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.set(CO2, FULL_LEVEL, None).unwrap();

    service.observe(acidic());
    service.tick(Instant::now());

    let state = service.state();
    assert!(!output(&state, CO2).on);
    assert!(output(&state, RETURN).on);
    assert_eq!(hardware.writes().last(), Some(&(CO2, 0)));
}

#[tokio::test(start_paused = true)]
async fn co2_opens_again_as_soon_as_the_ph_recovers() {
    let (service, _) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.observe(acidic());
    assert!(service.set(CO2, FULL_LEVEL, None).is_err());

    service.observe(safe());

    assert!(service.set(CO2, FULL_LEVEL, None).is_ok());
}

#[tokio::test(start_paused = true)]
async fn disabled_interlocks_allow_a_blocked_output() {
    let (service, _) = service();
    service.observe(dry_pump_chamber());

    let state = service.set_interlocks(false);
    assert!(!state.interlocks.enabled);
    assert!(state.interlocks.blocked.is_empty());

    assert!(service.set(RETURN, FULL_LEVEL, None).is_ok());
}

#[tokio::test(start_paused = true)]
async fn disabled_interlocks_do_not_chain_switch_offs() {
    let (service, hardware) = service();
    service.set_interlocks(false);
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.set(UV, FULL_LEVEL, None).unwrap();
    hardware.clear();

    service.set(RETURN, 0, None).unwrap();

    assert_eq!(hardware.writes(), [(RETURN, 0)]);
}

#[tokio::test(start_paused = true)]
async fn re_enabling_interlocks_switches_blocked_outputs_off_at_once() {
    let (service, _) = service();
    service.observe(dry_pump_chamber());
    service.set_interlocks(false);
    service.set(RETURN, FULL_LEVEL, None).unwrap();

    let state = service.set_interlocks(true);

    assert!(!output(&state, RETURN).on);
}

fn drained() -> DebugConditions {
    DebugConditions {
        system_drained: true,
        ..safe()
    }
}

#[tokio::test(start_paused = true)]
async fn system_drained_blocks_heater_and_uv_in_debug() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.set(UV, FULL_LEVEL, None).unwrap();
    service.set(TANK_HEATER, FULL_LEVEL, None).unwrap();
    hardware.clear();

    service.observe(drained());
    service.tick(Instant::now());

    let state = service.state();
    for blocked in [RETURN, UV, TANK_HEATER, CO2] {
        assert!(!output(&state, blocked).on);
    }
    for blocked in [RETURN, TANK_HEATER] {
        assert_eq!(
            service.set(blocked, FULL_LEVEL, None),
            Err(DebugError::Blocked(DebugBlocker::SystemDrained))
        );
    }
    assert!(service.set(UV, FULL_LEVEL, None).is_err());
    assert!(service.set(WHITE, 30, None).is_ok());
}

#[tokio::test(start_paused = true)]
async fn system_drained_holds_when_debug_interlocks_are_off() {
    let (service, _) = service();
    service.set_interlocks(false);
    service.set(UV, FULL_LEVEL, None).unwrap();
    service.set(TANK_HEATER, FULL_LEVEL, None).unwrap();

    service.observe(drained());
    service.tick(Instant::now());

    let state = service.state();
    assert!(!output(&state, UV).on);
    assert!(!output(&state, TANK_HEATER).on);
    for blocked in [RETURN, UV, TANK_HEATER, CO2] {
        assert_eq!(
            service.set(blocked, FULL_LEVEL, None),
            Err(DebugError::Blocked(DebugBlocker::SystemDrained))
        );
    }
    assert!(service
        .set(DebugOutput::Pump(PumpId::Makeup), FULL_LEVEL, None)
        .is_ok());
}
