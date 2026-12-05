use std::time::Duration;

use tokio::time::Instant;

use super::{output, service, FakeHardware, LIMITS};
use crate::application::debug::DebugOutputs;
use crate::domain::debug::{DebugOutput, FULL_LEVEL};
use crate::domain::heater::HeaterId;
use crate::domain::lighting::RgbwChannel;
use crate::domain::pump::PumpId;
use crate::ports::inbound::{DebugControl, DebugError};

const RETURN: DebugOutput = DebugOutput::Pump(PumpId::Return);
const RED: DebugOutput = DebugOutput::Rgbw(RgbwChannel::Red);
const TANK_HEATER: DebugOutput = DebugOutput::Heater(HeaterId::Tank);

#[test]
fn starts_with_everything_off_and_interlocks_on() {
    let service = DebugOutputs::new(FakeHardware::default(), LIMITS);
    let state = service.state();

    assert!(state.interlocks.enabled);
    assert_eq!(state.outputs.len(), DebugOutput::COUNT);
    assert!(state
        .outputs
        .iter()
        .all(|dto| !dto.on && dto.remaining_s.is_none()));
}

#[test]
fn only_rgbw_reports_a_duty() {
    let (service, _) = service();
    let state = service.state();

    assert_eq!(output(&state, RED).duty_percent, Some(0));
    assert_eq!(output(&state, RETURN).duty_percent, None);
}

#[tokio::test(start_paused = true)]
async fn switching_on_drives_the_output_and_starts_the_default_limit() {
    let (service, hardware) = service();

    let state = service.set(RETURN, FULL_LEVEL, None).unwrap();

    assert_eq!(hardware.writes(), [(RETURN, FULL_LEVEL)]);
    assert!(output(&state, RETURN).on);
    assert_eq!(output(&state, RETURN).remaining_s, Some(600));
}

#[tokio::test(start_paused = true)]
async fn heaters_default_to_their_own_limit() {
    let (service, _) = service();

    let state = service.set(TANK_HEATER, FULL_LEVEL, None).unwrap();

    assert_eq!(output(&state, TANK_HEATER).remaining_s, Some(120));
}

#[tokio::test(start_paused = true)]
async fn a_requested_duration_within_the_limit_is_used() {
    let (service, _) = service();

    let state = service.set(TANK_HEATER, FULL_LEVEL, Some(30)).unwrap();

    assert_eq!(output(&state, TANK_HEATER).remaining_s, Some(30));
}

#[test]
fn a_duration_over_the_limit_is_rejected_and_nothing_is_driven() {
    let (service, hardware) = service();

    assert!(matches!(
        service.set(TANK_HEATER, FULL_LEVEL, Some(121)),
        Err(DebugError::Invalid(_))
    ));
    assert!(hardware.writes().is_empty());
}

#[test]
fn a_zero_duration_is_rejected_and_nothing_is_driven() {
    let (service, hardware) = service();

    assert!(matches!(
        service.set(RETURN, FULL_LEVEL, Some(0)),
        Err(DebugError::Invalid(_))
    ));
    assert!(hardware.writes().is_empty());
}

#[test]
fn a_partial_level_on_a_relay_is_rejected() {
    let (service, _) = service();

    assert!(matches!(
        service.set(RETURN, 40, None),
        Err(DebugError::Invalid(_))
    ));
}

#[tokio::test(start_paused = true)]
async fn rgbw_takes_a_duty() {
    let (service, hardware) = service();

    let state = service.set(RED, 40, None).unwrap();

    assert_eq!(hardware.writes(), [(RED, 40)]);
    assert_eq!(output(&state, RED).duty_percent, Some(40));
    assert!(output(&state, RED).on);
}

#[tokio::test(start_paused = true)]
async fn switching_off_clears_the_countdown() {
    let (service, _) = service();
    service.set(RETURN, FULL_LEVEL, None).unwrap();

    let state = service.set(RETURN, 0, Some(5)).unwrap();

    assert!(!output(&state, RETURN).on);
    assert_eq!(output(&state, RETURN).remaining_s, None);
}

#[tokio::test(start_paused = true)]
async fn an_output_switches_off_when_its_time_runs_out() {
    let (service, hardware) = service();
    service.set(RETURN, FULL_LEVEL, Some(30)).unwrap();

    tokio::time::advance(Duration::from_secs(29)).await;
    service.tick(Instant::now());
    assert!(output(&service.state(), RETURN).on);

    tokio::time::advance(Duration::from_secs(1)).await;
    service.tick(Instant::now());

    assert!(!output(&service.state(), RETURN).on);
    assert_eq!(hardware.writes().last(), Some(&(RETURN, 0)));
}

#[tokio::test(start_paused = true)]
async fn switching_on_again_restarts_the_countdown() {
    let (service, _) = service();
    service.set(RETURN, FULL_LEVEL, Some(30)).unwrap();
    tokio::time::advance(Duration::from_secs(20)).await;

    let state = service.set(RETURN, FULL_LEVEL, Some(30)).unwrap();

    assert_eq!(output(&state, RETURN).remaining_s, Some(30));
}

#[tokio::test(start_paused = true)]
async fn auto_off_works_with_interlocks_disabled() {
    let (service, hardware) = service();
    service.set_interlocks(false);
    service.set(RETURN, FULL_LEVEL, Some(5)).unwrap();

    tokio::time::advance(Duration::from_secs(5)).await;
    service.tick(Instant::now());

    assert!(!output(&service.state(), RETURN).on);
    assert_eq!(hardware.writes().last(), Some(&(RETURN, 0)));
}
