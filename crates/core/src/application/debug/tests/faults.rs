use std::time::Duration;

use tokio::time::Instant;

use super::{leaking, output, service, Failure};
use crate::domain::debug::{DebugOutput, FULL_LEVEL};
use crate::domain::heater::HeaterId;
use crate::domain::pump::PumpId;
use crate::domain::reservoir::ReservoirChannel;
use crate::ports::inbound::{DebugControl, DebugError};

const RETURN: DebugOutput = DebugOutput::Pump(PumpId::Return);
const UV: DebugOutput = DebugOutput::Pump(PumpId::Uv);
const MIXER: DebugOutput = DebugOutput::Reservoir(ReservoirChannel::Mixer);
const TANK_HEATER: DebugOutput = DebugOutput::Heater(HeaterId::Tank);
const CO2: DebugOutput = DebugOutput::Co2;

#[test]
fn a_hardware_error_reports_a_fault_and_switches_the_output_off() {
    let (service, hardware) = service();
    hardware.fail(RETURN, Failure::SwitchingOn);

    assert_eq!(
        service.set(RETURN, FULL_LEVEL, None),
        Err(DebugError::Hardware("relay refused"))
    );

    let state = service.state();
    assert!(!output(&state, RETURN).on);
    assert_eq!(output(&state, RETURN).fault, Some("relay refused"));
    assert_eq!(hardware.writes(), [(RETURN, 0)]);
}

#[tokio::test(start_paused = true)]
async fn a_later_successful_change_clears_the_fault() {
    let (service, hardware) = service();
    hardware.fail(RETURN, Failure::SwitchingOn);
    let _ = service.set(RETURN, FULL_LEVEL, None);
    hardware.recover();

    let state = service.set(RETURN, FULL_LEVEL, None).unwrap();

    assert_eq!(output(&state, RETURN).fault, None);
}

#[tokio::test(start_paused = true)]
async fn a_failed_auto_off_is_recorded_as_a_fault() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, Some(5)).unwrap();
    hardware.fail(RETURN, Failure::Always);

    tokio::time::advance(Duration::from_secs(5)).await;
    service.tick(Instant::now());

    assert_eq!(
        output(&service.state(), RETURN).fault,
        Some("relay refused")
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_switch_on_cascades_the_follow_up_switch_off() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.set(UV, FULL_LEVEL, None).unwrap();
    service.set(CO2, FULL_LEVEL, None).unwrap();
    hardware.fail(RETURN, Failure::SwitchingOn);
    hardware.clear();

    assert_eq!(
        service.set(RETURN, FULL_LEVEL, None),
        Err(DebugError::Hardware("relay refused"))
    );

    assert_eq!(hardware.writes(), [(UV, 0), (CO2, 0), (RETURN, 0)]);
    let state = service.state();
    assert!(!output(&state, RETURN).on);
    assert_eq!(output(&state, RETURN).fault, Some("relay refused"));
}

#[test]
fn a_dead_output_that_was_off_stays_off_with_a_fault() {
    let (service, hardware) = service();
    hardware.fail(RETURN, Failure::Always);

    assert_eq!(
        service.set(RETURN, FULL_LEVEL, None),
        Err(DebugError::Hardware("relay refused"))
    );

    let state = service.state();
    assert!(!output(&state, RETURN).on);
    assert_eq!(output(&state, RETURN).remaining_s, None);
    assert_eq!(output(&state, RETURN).fault, Some("relay refused"));
    assert!(hardware.writes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_dead_output_that_was_on_keeps_reporting_on_with_its_old_countdown() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, Some(30)).unwrap();
    hardware.fail(RETURN, Failure::Always);
    hardware.clear();

    assert_eq!(
        service.set(RETURN, FULL_LEVEL, None),
        Err(DebugError::Hardware("relay refused"))
    );

    let state = service.state();
    assert!(output(&state, RETURN).on);
    assert_eq!(output(&state, RETURN).remaining_s, Some(30));
    assert_eq!(output(&state, RETURN).fault, Some("relay refused"));
    assert!(hardware.writes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn all_off_drives_every_output_off_dependents_first() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    hardware.clear();

    let state = service.all_off().unwrap();

    let writes = hardware.writes();
    assert_eq!(writes.len(), DebugOutput::COUNT);
    assert!(writes.iter().all(|(_, level)| *level == 0));
    let position = |target: DebugOutput| writes.iter().position(|(o, _)| *o == target).unwrap();
    assert!(position(UV) < position(RETURN));
    assert!(position(DebugOutput::Co2) < position(RETURN));
    assert!(
        position(DebugOutput::Reservoir(ReservoirChannel::Booster))
            < position(DebugOutput::Reservoir(ReservoirChannel::RoValve))
    );
    assert!(state.outputs.iter().all(|dto| !dto.on));
}

#[tokio::test(start_paused = true)]
async fn all_off_keeps_going_after_an_error() {
    let (service, hardware) = service();
    hardware.fail(MIXER, Failure::Always);

    assert_eq!(
        service.all_off(),
        Err(DebugError::Hardware("relay refused"))
    );
    assert_eq!(hardware.writes().len(), DebugOutput::COUNT - 1);
    let state = service.state();
    assert_eq!(output(&state, MIXER).fault, Some("relay refused"));
    assert!(state
        .outputs
        .iter()
        .filter(|dto| !(dto.group == MIXER.group() && dto.id == MIXER.id()))
        .all(|dto| !dto.on && dto.fault.is_none()));
}

#[tokio::test(start_paused = true)]
async fn a_failing_dependent_does_not_keep_the_return_pump_on() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.set(UV, FULL_LEVEL, None).unwrap();
    hardware.fail(UV, Failure::Always);

    assert_eq!(
        service.set(RETURN, 0, None),
        Err(DebugError::Hardware("relay refused"))
    );

    let state = service.state();
    assert!(!output(&state, RETURN).on);
    assert_eq!(output(&state, RETURN).fault, None);
    assert_eq!(output(&state, UV).fault, Some("relay refused"));
}

#[tokio::test(start_paused = true)]
async fn a_leak_stops_every_drivable_relay_in_one_tick_despite_a_failing_dependent() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();
    service.set(UV, FULL_LEVEL, None).unwrap();
    service.set(CO2, FULL_LEVEL, None).unwrap();
    service.set(TANK_HEATER, FULL_LEVEL, None).unwrap();
    hardware.fail(UV, Failure::Always);

    service.observe(leaking());
    service.tick(Instant::now());

    let state = service.state();
    assert!(!output(&state, RETURN).on);
    assert!(!output(&state, CO2).on);
    assert!(!output(&state, TANK_HEATER).on);
    assert_eq!(output(&state, UV).fault, Some("relay refused"));
}
