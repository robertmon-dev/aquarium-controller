use super::*;
use crate::domain::metrics::RunMode;

fn sources() -> TelemetrySources<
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
    FakeCo2,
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
        co2: FakeCo2(None),
    }
}

#[tokio::test]
async fn reports_the_normal_run_mode_by_default() {
    let sink = RecordingSink::default();

    TelemetryCollector::new(sources(), &sink, config())
        .sample()
        .await;

    assert_eq!(sink.last().run_mode, RunMode::Normal);
}

#[tokio::test]
async fn reports_the_configured_run_mode() {
    let sink = RecordingSink::default();

    TelemetryCollector::new(
        sources(),
        &sink,
        TelemetryConfig {
            run_mode: RunMode::Debug,
            ..config()
        },
    )
    .sample()
    .await;

    assert_eq!(sink.last().run_mode, RunMode::Debug);
}

#[test]
fn a_snapshot_without_run_mode_deserializes_as_normal() {
    let mut value = serde_json::to_value(TankTelemetryDto::empty()).unwrap();
    value.as_object_mut().unwrap().remove("run_mode");

    let dto: TankTelemetryDto = serde_json::from_value(value).unwrap();

    assert_eq!(dto.run_mode, RunMode::Normal);
}

#[test]
fn run_mode_serializes_in_snake_case() {
    let mut dto = TankTelemetryDto::empty();
    dto.run_mode = RunMode::Debug;

    let value = serde_json::to_value(dto).unwrap();

    assert_eq!(value["run_mode"], "debug");
}
