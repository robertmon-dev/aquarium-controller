use super::*;
use crate::domain::storage::{RecordFault, StorageFault, StorageRecordDto};
use crate::ports::outbound::StorageFaultSource;
use std::sync::Arc;

struct Storage(Mutex<Vec<StorageFault>>);

impl StorageFaultSource for Storage {
    fn storage_faults(&self) -> Vec<StorageFault> {
        self.0.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn carries_system_health_and_timestamp() {
    let sink = RecordingSink::default();
    collector(
        FakeReader::healthy(),
        FakeClock::synced_at_noon_in_june(),
        &sink,
    )
    .sample()
    .await;

    let s = sink.last();
    assert_eq!(s.timestamp_epoch_s, 1_750_000_000);
    assert_eq!(s.system_health.uptime_seconds, 3600);
    assert_eq!(s.system_health.wifi_rssi_dbm, Some(-57));
    assert!(s.system_health.storage_records.is_empty());
}

#[tokio::test]
async fn storage_faults_from_multiple_services_are_refreshed_on_republish() {
    let sink = RecordingSink::default();
    let pumps = Arc::new(Storage(Mutex::new(vec![StorageFault {
        record: "pump_ovr",
        fault: RecordFault::Unreadable,
    }])));
    let calibration = Arc::new(Storage(Mutex::new(vec![StorageFault {
        record: "cal_rec",
        fault: RecordFault::Damaged,
    }])));
    let mut collector = collector(
        FakeReader::healthy(),
        FakeClock::synced_at_noon_in_june(),
        &sink,
    )
    .with_storage_sources(vec![pumps.clone(), calibration]);

    collector.sample().await;

    assert_eq!(
        sink.last().system_health.storage_records,
        [
            StorageRecordDto {
                record: "pump_ovr".into(),
                state: RecordFault::Unreadable
            },
            StorageRecordDto {
                record: "cal_rec".into(),
                state: RecordFault::Damaged
            },
        ],
    );

    pumps.0.lock().unwrap().clear();
    collector.republish();
    let remaining = sink.last().system_health.storage_records;
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].record, "cal_rec");
}

#[tokio::test]
async fn an_unreadable_wifi_signal_is_reported_as_absent_not_zero() {
    let sink = RecordingSink::default();

    TelemetryCollector::new(
        TelemetrySources {
            temperature: FakeReader::healthy(),
            clock: FakeClock::synced_at_noon_in_june(),
            health: OfflineHealth,
            lighting: FakeLighting::unavailable(),
            levels: FakeLevels::all_dry(),
            analog: FakeAnalog::nothing_attached(),
            calibration: FakeCalibration::standard(),
            heaters: FakeHeaters(HeatersStatus::UNAVAILABLE),
            pumps: FakePumps(PumpsTelemetry::UNAVAILABLE, None),
            reservoir: NoReservoir,
            sump_light: FakeSumpLight(SumpLightStatus::UNAVAILABLE),
            co2: FakeCo2(None),
        },
        &sink,
        config(),
    )
    .sample()
    .await;

    assert_eq!(sink.last().system_health.wifi_rssi_dbm, None);
}

#[tokio::test]
async fn unsynced_clock_reports_zero_timestamp() {
    let sink = RecordingSink::default();
    collector(FakeReader::healthy(), FakeClock::unsynced(), &sink)
        .sample()
        .await;

    let s = sink.last();
    assert_eq!(s.timestamp_epoch_s, 0, "0 is a sentinel, not a faked date");
    assert_eq!(s.system_health.uptime_seconds, 12, "uptime is always known");
}
