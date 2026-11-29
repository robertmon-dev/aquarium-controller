use super::*;
use crate::domain::co2::{Co2Fault, Co2Mode, Co2Reason, PhLatch};

fn sources<G>(
    co2: G,
) -> TelemetrySources<
    FakeReader,
    FakeClock,
    FakeHealth,
    FakeLighting,
    FakeLevels,
    FakeAnalog,
    FakeCalibration,
    FakeHeaters,
    FakePumps,
    NoReservoir,
    FakeSumpLight,
    G,
> {
    TelemetrySources {
        temperature: FakeReader::healthy(),
        clock: FakeClock::synced_at_noon_in_june(),
        health: FakeHealth,
        lighting: FakeLighting::unavailable(),
        levels: FakeLevels::all_dry(),
        analog: FakeAnalog::nothing_attached(),
        calibration: FakeCalibration::standard(),
        heaters: FakeHeaters(HeatersStatus::UNAVAILABLE),
        pumps: FakePumps(PumpsTelemetry::UNAVAILABLE, None),
        reservoir: NoReservoir,
        sump_light: FakeSumpLight(SumpLightStatus::UNAVAILABLE),
        co2,
    }
}

async fn sampled<G: Co2StatusSource>(co2: G) -> TankTelemetryDto {
    let sink = RecordingSink::default();
    TelemetryCollector::new(sources(co2), &sink, config())
        .sample()
        .await;
    sink.last()
}

fn status() -> Co2StatusDto {
    Co2StatusDto {
        open: true,
        reason: None,
        mode: Co2Mode::ManualOn,
        override_expires_in_s: Some(600),
        manual_lock: false,
        ph_latch: None,
        lockout_unsaved: false,
        window: None,
        fault: None,
    }
}

#[tokio::test]
async fn an_open_valve_is_copied_into_the_snapshot() {
    let co2 = sampled(FakeCo2(Some(status()))).await.co2;

    assert!(co2.available);
    assert!(co2.solenoid_open);
    assert_eq!(co2.mode, Co2Mode::ManualOn);
    assert_eq!(co2.reason, None);
    assert!(!co2.manual_lock);
    assert!(!co2.ph_latched);
    assert!(!co2.lockout_unsaved);
    assert_eq!(co2.fault, None);
}

#[tokio::test]
async fn a_valve_fault_is_copied_into_the_snapshot() {
    let co2 = sampled(FakeCo2(Some(Co2StatusDto {
        fault: Some(Co2Fault::OutputError),
        ..status()
    })))
    .await
    .co2;

    assert!(co2.available);
    assert!(co2.solenoid_open);
    assert_eq!(co2.fault, Some(Co2Fault::OutputError));
}

#[tokio::test]
async fn a_closed_valve_carries_its_reason_lock_and_latch() {
    let co2 = sampled(FakeCo2(Some(Co2StatusDto {
        open: false,
        reason: Some(Co2Reason::ManualLock),
        mode: Co2Mode::Auto,
        override_expires_in_s: None,
        manual_lock: true,
        ph_latch: Some(PhLatch {
            tripped_at_epoch_s: Some(1_750_000_000),
            ph: 6.2,
        }),
        lockout_unsaved: true,
        ..status()
    })))
    .await
    .co2;

    assert!(co2.available);
    assert!(!co2.solenoid_open);
    assert_eq!(co2.reason, Some(Co2Reason::ManualLock));
    assert_eq!(co2.mode, Co2Mode::Auto);
    assert!(co2.manual_lock);
    assert!(co2.ph_latched);
    assert!(co2.lockout_unsaved);
}

#[tokio::test]
async fn without_a_co2_status_the_section_is_unavailable() {
    let co2 = sampled(FakeCo2(None)).await.co2;

    assert!(!co2.available);
    assert!(!co2.solenoid_open);
    assert_eq!(co2.reason, None);
    assert_eq!(co2.mode, Co2Mode::Auto);
    assert_eq!(co2.fault, None);
}

#[tokio::test]
async fn a_missing_co2_service_is_unavailable() {
    let co2 = sampled(None::<FakeCo2>).await.co2;

    assert!(!co2.available);
}

#[tokio::test]
async fn the_ph_reading_does_not_depend_on_the_co2_loop() {
    let sink = RecordingSink::default();
    TelemetryCollector::new(
        TelemetrySources {
            analog: FakeAnalog::ph_at(1.5),
            ..sources(FakeCo2(None))
        },
        &sink,
        config(),
    )
    .sample()
    .await;

    let co2 = sink.last().co2;
    assert!(co2.current_ph.is_some());
    assert!(!co2.available);
}
