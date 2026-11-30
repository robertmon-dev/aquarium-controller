use std::sync::Arc;
use std::time::Duration;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::*;
use crate::application::{PumpController, PumpService};
use crate::domain::pump::{
    Blocker, ChannelMode, LastOperations, Operation, OperationKind, OperationPlan, OperationResult,
    OperationState, PumpId, PumpSettings, PumpSettingsPatch, RuntimeCounters, TopOffWindow,
};
use crate::domain::storage::RecordFault;
use crate::domain::water::WaterLevelRole;
use crate::ports::inbound::{PumpControl, StartError};
use crate::ports::outbound::PumpRecord;
use tokio::time::Instant;

const STORAGE: Result<(), StartError> = Err(StartError::Blocked(Blocker::StorageUnavailable));
const OLD_HISTORY: &[u8] = br#"{"top_off":null,"water_change":null,"drained_at":500}"#;

fn unreadable(record: PumpRecord, bytes: &[u8]) -> Arc<VolatilePumpStore> {
    let store = Arc::new(VolatilePumpStore::default());
    store.put(record, bytes.to_vec());
    store.fail_reads(record, true);
    store
}

fn rig_on(store: &Arc<VolatilePumpStore>) -> Rig {
    let mut rig = Rig::build(Arc::clone(store), TestClock::synced(EPOCH), None);
    rig.tick(Some(&healthy()));
    rig
}

fn finish_a_top_off(rig: &mut Rig) {
    rig.service.start_top_off(2).expect("started");
    rig.run(8, Some(&healthy()));
    assert_eq!(rig.service.status().operation.state, OperationState::Idle);
}

#[tokio::test(start_paused = true)]
async fn recovered_settings_replace_the_defaults_and_take_the_patch() {
    let stored = PumpSettings {
        min_water_change_gap_h: 24,
        ..PumpSettings::DEFAULT
    };
    let store = unreadable(PumpRecord::Settings, &serde_json::to_vec(&stored).unwrap());
    let service = service_on(&store, TestClock::synced(EPOCH));
    store.fail_reads(PumpRecord::Settings, false);

    let applied = service
        .apply_settings(PumpSettingsPatch::default())
        .expect("stored");

    assert_eq!(applied.min_water_change_gap_h, 24);
    assert!(service.storage_faults().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_scheduled_top_off_uses_the_recovered_refill_stop_sensor() {
    let stop_sensor = Some(WaterLevelRole::SumpReturnLevel);
    let levels = snapshot(&[
        WaterLevelRole::SumpPump,
        WaterLevelRole::SumpReturnLevel,
        WaterLevelRole::SumpReserve,
        WaterLevelRole::ReservoirReady,
    ]);
    for (default_stop, stored_stop) in [(None, stop_sensor), (stop_sensor, None)] {
        let defaults = PumpSettings {
            refill_stop_sensor: default_stop,
            ..PumpSettings::DEFAULT
        };
        let stored = PumpSettings {
            refill_stop_sensor: stored_stop,
            top_off: vec![TopOffWindow {
                cron: "0 10 * * sun".into(),
                duration_s: 60,
            }],
            ..PumpSettings::DEFAULT
        };
        let store = unreadable(PumpRecord::Settings, &serde_json::to_vec(&stored).unwrap());
        let clock = TestClock::synced(EPOCH);
        clock.set_civil(Some(sunday_ten_am()));
        let service = Arc::new(PumpService::new(defaults, Arc::clone(&store), clock, None));
        let outputs = RecordingOutputs::default();
        let mut controller = PumpController::new(outputs.clone(), Arc::clone(&service), timing());
        store.fail_reads(PumpRecord::Settings, false);

        controller.tick(Some(&levels), Instant::now());

        assert_eq!(
            outputs.state()[PumpId::Makeup.index()],
            stored_stop.is_none()
        );
        assert_eq!(
            service
                .status()
                .last_skipped
                .and_then(|window| window.blocked_by),
            stored_stop.map(|_| Blocker::SumpFull),
        );
    }
}

#[tokio::test(start_paused = true)]
async fn recovered_overrides_are_stored_once_merged() {
    let store = unreadable(PumpRecord::Overrides, br#"[null,{"expires_at":null}]"#);
    let service = service_on(&store, TestClock::synced(EPOCH));
    service
        .set_override(PumpId::Return, Some(600))
        .expect("applied");
    store.fail_reads(PumpRecord::Overrides, false);

    service.persist_pending();

    assert_eq!(
        store.get(PumpRecord::Overrides),
        Some(br#"[{"expires_at":1700000600},{"expires_at":null}]"#.to_vec())
    );
}

#[tokio::test(start_paused = true)]
async fn an_override_cleared_while_unread_does_not_come_back() {
    let store = unreadable(
        PumpRecord::Overrides,
        br#"[{"expires_at":1700000600},null]"#,
    );
    let service = service_on(&store, TestClock::synced(EPOCH));
    service.clear_override(PumpId::Return).expect("cleared");
    store.fail_reads(PumpRecord::Overrides, false);

    service.persist_pending();

    assert_eq!(
        service.status().channels.get(PumpId::Return).mode,
        ChannelMode::Auto
    );
    assert_eq!(
        store.get(PumpRecord::Overrides),
        Some(br#"[null,null]"#.to_vec())
    );
}

#[tokio::test(start_paused = true)]
async fn a_second_clear_after_recovery_is_stored_without_a_control_pass() {
    let store = unreadable(PumpRecord::Overrides, br#"[null,{"expires_at":null}]"#);
    let service = service_on(&store, TestClock::synced(EPOCH));
    service.clear_override(PumpId::Uv).unwrap();
    store.fail_reads(PumpRecord::Overrides, false);

    service.clear_override(PumpId::Uv).unwrap();

    let rebooted = service_on(&store, TestClock::synced(EPOCH));
    assert_eq!(
        rebooted.status().channels.get(PumpId::Uv).mode,
        ChannelMode::Auto
    );
    assert_eq!(
        store.get(PumpRecord::Overrides),
        Some(b"[null,null]".to_vec())
    );
}

#[tokio::test(start_paused = true)]
async fn a_runtime_reset_without_time_sync_outlives_the_recovery() {
    let stored = serde_json::to_vec(&RuntimeCounters {
        runtime_s: [100, 200, 0, 0],
        reset_at: [None; 4],
    })
    .unwrap();
    let store = unreadable(PumpRecord::Runtime, &stored);
    let service = service_on(&store, TestClock::unsynced());
    service.reset_runtime(PumpId::Return);
    store.fail_reads(PumpRecord::Runtime, false);

    service.persist_pending();
    service.flush_runtime();

    let saved: RuntimeCounters = decode(&store, PumpRecord::Runtime).expect("saved");
    assert_eq!(saved.runtime_s, [0, 200, 0, 0]);
}

#[tokio::test(start_paused = true)]
async fn a_recovered_history_lets_a_water_change_through() {
    let store = unreadable(
        PumpRecord::LastOperations,
        br#"{"top_off":null,"water_change":null}"#,
    );
    let service = service_on(&store, TestClock::synced(EPOCH));
    observe(&service, Some(HEALTHY));
    assert_eq!(service.start_water_change(PLAN), STORAGE);
    store.fail_reads(PumpRecord::LastOperations, false);

    assert_eq!(service.start_water_change(PLAN), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn top_offs_keep_running_while_the_history_cannot_be_read() {
    let store = unreadable(PumpRecord::LastOperations, OLD_HISTORY);
    let mut rig = rig_on(&store);
    finish_a_top_off(&mut rig);

    finish_a_top_off(&mut rig);

    assert_eq!(
        store.get(PumpRecord::LastOperations),
        Some(OLD_HISTORY.to_vec())
    );
    store.fail_reads(PumpRecord::LastOperations, false);
    tokio::time::advance(Duration::from_secs(10)).await;
    rig.run(2, Some(&healthy()));
    let saved: LastOperations = decode(&store, PumpRecord::LastOperations).expect("saved");
    assert!(saved.top_off.is_some());
    assert_eq!(saved.drained_at, Some(500));
}

#[tokio::test(start_paused = true)]
async fn a_reboot_before_the_history_reads_again_keeps_its_entries() {
    let store = unreadable(PumpRecord::LastOperations, OLD_HISTORY);
    let mut rig = rig_on(&store);
    finish_a_top_off(&mut rig);
    store.fail_reads(PumpRecord::LastOperations, false);

    let rebooted = service_on(&store, TestClock::synced(EPOCH + 60));
    rebooted.persist_pending();

    let saved: LastOperations = decode(&store, PumpRecord::LastOperations).expect("saved");
    assert_eq!(
        saved.top_off.map(|record| record.kind),
        Some(OperationKind::TopOff)
    );
    assert_eq!(saved.drained_at, Some(500));
}

#[tokio::test(start_paused = true)]
async fn a_window_that_ran_before_the_reboot_does_not_refire_after_the_recovery() {
    let store = Arc::new(VolatilePumpStore::default());
    let clock = TestClock::synced(EPOCH);
    schedule_top_off_on(service_on(&store, Arc::clone(&clock)).as_ref());
    let ran = Operation::start(OperationPlan::top_off(60), Some(EPOCH))
        .record(OperationResult::Completed);
    let history = LastOperations {
        top_off: Some(ran),
        ..LastOperations::default()
    };
    store.put(
        PumpRecord::LastOperations,
        serde_json::to_vec(&history).unwrap(),
    );
    store.fail_reads(PumpRecord::LastOperations, true);
    clock.set_civil(Some(sunday_ten_am()));
    let service = service_on(&store, Arc::clone(&clock));
    store.fail_reads(PumpRecord::LastOperations, false);

    assert!(!service.fire_due_windows(Some(HEALTHY)));
    assert!(service.storage_faults().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_record_found_damaged_on_recovery_is_reported_and_can_be_written() {
    let store = unreadable(PumpRecord::Settings, b"{}");
    let service = service_on(&store, TestClock::synced(EPOCH));
    store.fail_reads(PumpRecord::Settings, false);
    store.damage(PumpRecord::Settings, true);

    service.persist_pending();
    assert_eq!(service.storage_faults()[0].fault, RecordFault::Damaged);

    service
        .apply_settings(PumpSettingsPatch::default())
        .expect("stored");
    assert!(service.storage_faults().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_still_unreadable_record_is_retried_on_a_pass_every_ten_seconds() {
    let store = unreadable(PumpRecord::Overrides, br#"[null,null]"#);
    let service = service_on(&store, TestClock::synced(EPOCH));
    service.persist_pending();
    store.fail_reads(PumpRecord::Overrides, false);

    tokio::time::advance(Duration::from_secs(9)).await;
    service.persist_pending();
    assert!(!service.storage_faults().is_empty());

    tokio::time::advance(Duration::from_secs(1)).await;
    service.persist_pending();
    assert!(service.storage_faults().is_empty());
}

#[test]
fn cancelling_waits_for_a_readable_checkpoint_and_survives_reboot() {
    let (_, store) = service_and_store();
    seed_checkpoint(&store, interrupted_drain(EPOCH), Some(EPOCH));
    store.fail_reads(PumpRecord::Checkpoint, true);
    let service = service_on(&store, TestClock::synced(EPOCH));

    assert!(matches!(
        service.cancel(OperationKind::WaterChange),
        Err(crate::ports::inbound::CancelError::NotPersisted(_))
    ));
    store.fail_reads(PumpRecord::Checkpoint, false);
    service.cancel(OperationKind::WaterChange).unwrap();

    let rig = rig_on(&store);
    assert_eq!(rig.service.status().operation.state, OperationState::Idle);
    assert!(!rig.pins()[PumpId::Drain.index()]);
}

#[test]
fn a_recovered_water_change_stays_suspended_across_reboots_until_manual_resume() {
    let (_, store) = service_and_store();
    seed_checkpoint(&store, interrupted_drain(EPOCH), Some(EPOCH));
    store.fail_reads(PumpRecord::Checkpoint, true);
    let service = service_on(&store, TestClock::synced(EPOCH));
    store.fail_reads(PumpRecord::Checkpoint, false);
    service.persist_pending();
    assert_eq!(service.status().operation.state, OperationState::Suspended);

    let mut rig = rig_on(&store);
    assert_eq!(
        rig.service.status().operation.state,
        OperationState::Suspended
    );
    assert!(!rig.pins()[PumpId::Drain.index()]);
    rig.service.resume(OperationKind::WaterChange).unwrap();
    rig.tick(Some(&healthy()));
    assert!(rig.pins()[PumpId::Drain.index()]);
}

#[test]
fn failed_suspension_write_blocks_starts_and_cancel_until_storage_recovers() {
    use crate::application::pump::bench::{Bench, FlakyStore};
    let store = Arc::new(FlakyStore::default());
    seed_checkpoint(&store.inner, interrupted_drain(EPOCH), Some(EPOCH));
    store.inner.fail_reads(PumpRecord::Checkpoint, true);
    let mut bench = Bench::on(Arc::clone(&store), TestClock::synced(EPOCH));
    store.refuse(true);
    store.inner.fail_reads(PumpRecord::Checkpoint, false);
    bench.tick(&healthy());
    assert_eq!(bench.service.start_top_off(60), STORAGE);
    assert!(bench.service.cancel(OperationKind::WaterChange).is_err());
    assert!(!bench.outputs.switched_on(PumpId::Drain));
    store.refuse(false);
    bench.service.cancel(OperationKind::WaterChange).unwrap();
    assert!(!store.holds_checkpoint());
}

#[test]
fn a_manual_top_off_uses_the_latest_snapshot_with_the_recovered_sensor() {
    let sensor = Some(WaterLevelRole::SumpReturnLevel);
    let levels = snapshot(&[
        WaterLevelRole::SumpReturnLevel,
        WaterLevelRole::SumpPump,
        WaterLevelRole::SumpReserve,
        WaterLevelRole::ReservoirReady,
    ]);
    for (boot, saved) in [(sensor, None), (None, sensor)] {
        let defaults = PumpSettings {
            refill_stop_sensor: boot,
            ..PumpSettings::DEFAULT
        };
        let stored = PumpSettings {
            refill_stop_sensor: saved,
            ..PumpSettings::DEFAULT
        };
        let store = unreadable(PumpRecord::Settings, &serde_json::to_vec(&stored).unwrap());
        let service = Arc::new(PumpService::new(
            defaults,
            Arc::clone(&store),
            TestClock::synced(EPOCH),
            None,
        ));
        let mut controller =
            PumpController::new(RecordingOutputs::default(), Arc::clone(&service), timing());
        controller.tick(Some(&levels), Instant::now());
        store.fail_reads(PumpRecord::Settings, false);
        let expected = if saved.is_some() {
            Err(StartError::Blocked(Blocker::SumpFull))
        } else {
            Ok(())
        };
        assert_eq!(service.start_top_off(30), expected);
    }
}
