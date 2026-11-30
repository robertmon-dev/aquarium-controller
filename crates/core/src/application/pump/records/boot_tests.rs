use std::sync::Arc;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::*;
use crate::domain::pump::{Blocker, ChannelMode, PumpId};
use crate::ports::inbound::{PumpControl, StartError};
use crate::ports::outbound::PumpRecord;

const STORAGE: Result<(), StartError> = Err(StartError::Blocked(Blocker::StorageUnavailable));

fn unreadable(record: PumpRecord) -> Arc<VolatilePumpStore> {
    let store = Arc::new(VolatilePumpStore::default());
    store.fail_reads(record, true);
    store
}

#[tokio::test(start_paused = true)]
async fn an_unreadable_return_hold_starts_held() {
    let store = unreadable(PumpRecord::ReturnHold);
    store.put(PumpRecord::ReturnHold, b"false".to_vec());

    let service = service_on(&store, TestClock::synced(EPOCH));

    assert!(service.status().return_held_after_drain);
}

#[tokio::test(start_paused = true)]
async fn unreadable_overrides_start_with_no_override_and_report_the_record() {
    let store = unreadable(PumpRecord::Overrides);
    store.put(
        PumpRecord::Overrides,
        br#"[{"expires_at":null},null]"#.to_vec(),
    );

    let service = service_on(&store, TestClock::synced(EPOCH));

    assert_eq!(
        service.status().channels.get(PumpId::Return).mode,
        ChannelMode::Auto
    );
    assert_eq!(service.storage_faults()[0].record, "pump_ovr");
}

#[tokio::test(start_paused = true)]
async fn an_unreadable_checkpoint_refuses_every_start() {
    let store = unreadable(PumpRecord::Checkpoint);
    let service = service_on(&store, TestClock::synced(EPOCH));
    observe(&service, Some(HEALTHY));

    assert_eq!(service.start_top_off(60), STORAGE);
    assert_eq!(service.start_water_change(PLAN), STORAGE);
}

#[tokio::test(start_paused = true)]
async fn an_unreadable_history_refuses_a_water_change_but_not_a_top_off() {
    let store = unreadable(PumpRecord::LastOperations);
    let service = service_on(&store, TestClock::synced(EPOCH));
    observe(&service, Some(HEALTHY));

    assert_eq!(service.start_water_change(PLAN), STORAGE);
    assert_eq!(service.start_top_off(60), Ok(()));
}

#[tokio::test(start_paused = true)]
async fn a_service_built_from_readable_records_reports_no_fault() {
    let store = Arc::new(VolatilePumpStore::default());
    store.put(PumpRecord::ReturnHold, b"true".to_vec());
    store.put(
        PumpRecord::Overrides,
        br#"[{"expires_at":null},null]"#.to_vec(),
    );

    let service = service_on(&store, TestClock::synced(EPOCH));

    assert!(service.status().return_held_after_drain);
    assert!(service.storage_faults().is_empty());
}
