use super::*;
use crate::domain::storage::{RecordFault, StorageFault, StorageRecordDto};
use crate::domain::supervision::{
    LastReset, LoopHealthDto, LoopName, ResetReason, WatchdogDto, WatchdogState,
};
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
    assert_eq!(s.system_health.last_reset, None);
    assert_eq!(s.system_health.watchdog, None);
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

struct SupervisedHealth;

impl SystemHealthProvider for SupervisedHealth {
    fn wifi_rssi_dbm(&self) -> Option<i8> {
        Some(-60)
    }

    fn free_heap_kb(&self) -> u32 {
        180
    }

    fn min_free_stack_kb(&self) -> u32 {
        24
    }

    fn last_reset(&self) -> Option<LastReset> {
        Some(LastReset {
            reason: ResetReason::TaskWatchdog,
            stalled_loop: Some(LoopName::Lighting),
            boot_id: 42,
        })
    }

    fn watchdog(&self) -> Option<WatchdogDto> {
        Some(WatchdogDto {
            state: WatchdogState::Armed,
            loops: vec![LoopHealthDto {
                name: LoopName::Flood,
                silent_ms: 100,
                max_silent_ms: 300,
                budget_ms: 2000,
            }],
        })
    }
}

#[tokio::test]
async fn reports_the_last_reset_and_the_watchdog() {
    let sink = RecordingSink::default();

    TelemetryCollector::new(
        TelemetrySources {
            temperature: FakeReader::healthy(),
            clock: FakeClock::synced_at_noon_in_june(),
            health: SupervisedHealth,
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

    let health = sink.last().system_health;
    let reset = health.last_reset.unwrap();
    assert_eq!(reset.reason, ResetReason::TaskWatchdog);
    assert!(reset.unexpected);
    assert_eq!(reset.stalled_loop, Some(LoopName::Lighting));
    assert_eq!(reset.boot_id, 42);
    assert_eq!(
        health.watchdog,
        Some(WatchdogDto {
            state: WatchdogState::Armed,
            loops: vec![LoopHealthDto {
                name: LoopName::Flood,
                silent_ms: 100,
                max_silent_ms: 300,
                budget_ms: 2000,
            }],
        })
    );
}
