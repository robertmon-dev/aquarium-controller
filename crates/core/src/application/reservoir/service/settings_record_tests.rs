use std::sync::Arc;

use crate::adapters::outbound::memory::VolatileReservoirStore;
use crate::application::reservoir::fixtures::TestClock;
use crate::application::reservoir::observe::Observation;
use crate::application::reservoir::{ReservoirService, ReservoirTiming};
use crate::domain::reservoir::{ReservoirChannel, ReservoirSettings, ReservoirSettingsPatch};
use crate::domain::storage::{RecordFault, StorageFault};
use crate::ports::inbound::{ReservoirControl, ReservoirSettingsError};
use crate::ports::outbound::{ReservoirRecord, ReservoirStore};

type Store = Arc<VolatileReservoirStore>;

const STORED_SETTINGS: ReservoirSettings = ReservoirSettings {
    auto_fill: true,
    ..ReservoirSettings::DEFAULT
};

fn service_on(store: &Store) -> ReservoirService<Store, Arc<TestClock>> {
    ReservoirService::new(
        ReservoirSettings::DEFAULT,
        Arc::clone(store),
        TestClock::synced(),
        None,
        ReservoirTiming::DEFAULT,
    )
}

fn holding(record: ReservoirRecord, bytes: &[u8]) -> Store {
    let store = Store::default();
    store.put(record, bytes.to_vec());
    store
}

fn encoded_settings() -> Vec<u8> {
    serde_json::to_vec(&STORED_SETTINGS).unwrap()
}

fn debounce_patch() -> ReservoirSettingsPatch {
    ReservoirSettingsPatch {
        refill_debounce_s: Some(900),
        ..Default::default()
    }
}

fn runtime_seconds(store: &Store) -> [u64; 4] {
    serde_json::from_slice(&store.get(ReservoirRecord::Runtime).unwrap()).unwrap()
}

#[test]
fn unreadable_barrel_settings_refuse_a_patch_and_keep_the_record() {
    let store = holding(ReservoirRecord::Settings, &encoded_settings());
    store.fail_reads(ReservoirRecord::Settings, true);
    let service = service_on(&store);

    assert_eq!(service.settings(), ReservoirSettings::DEFAULT);
    assert!(matches!(
        service.apply_settings(debounce_patch()),
        Err(ReservoirSettingsError::NotPersisted(_))
    ));
    assert_eq!(
        store.get(ReservoirRecord::Settings),
        Some(encoded_settings())
    );
}

#[test]
fn a_barrel_patch_after_recovery_keeps_the_stored_fields() {
    let store = holding(ReservoirRecord::Settings, &encoded_settings());
    store.fail_reads(ReservoirRecord::Settings, true);
    let service = service_on(&store);
    store.fail_reads(ReservoirRecord::Settings, false);

    let applied = service.apply_settings(debounce_patch()).unwrap();

    assert!(applied.auto_fill);
    assert_eq!(applied.refill_debounce_s, 900);
    assert_eq!(service.settings(), applied);
}

#[test]
fn barrel_settings_that_do_not_decode_count_as_damaged_and_can_be_replaced() {
    let store = holding(ReservoirRecord::Settings, b"{not json");
    let service = service_on(&store);

    assert_eq!(
        service.storage_faults(),
        vec![StorageFault {
            record: ReservoirRecord::Settings.key(),
            fault: RecordFault::Damaged,
        }]
    );

    service.apply_settings(debounce_patch()).unwrap();
    assert!(service.storage_faults().is_empty());
}

#[test]
fn barrel_runtime_is_not_flushed_over_an_unreadable_record() {
    let stored = serde_json::to_vec(&[100_u64, 0, 0, 0]).unwrap();
    let store = holding(ReservoirRecord::Runtime, &stored);
    store.fail_reads(ReservoirRecord::Runtime, true);
    let service = service_on(&store);

    service.flush_runtime();

    assert_eq!(store.get(ReservoirRecord::Runtime), Some(stored));
    assert_eq!(
        service.storage_faults(),
        vec![StorageFault {
            record: ReservoirRecord::Runtime.key(),
            fault: RecordFault::Unreadable,
        }]
    );
}

#[test]
fn recovered_barrel_runtime_adds_the_stored_seconds_once() {
    let store = holding(ReservoirRecord::Runtime, b"[100,0,0,0]");
    store.fail_reads(ReservoirRecord::Runtime, true);
    let service = service_on(&store);
    service.lock().runtime_ms[0] = 5_000;
    store.fail_reads(ReservoirRecord::Runtime, false);

    service.flush_runtime();
    service.flush_runtime();

    assert_eq!(runtime_seconds(&store), [105, 0, 0, 0]);
    assert!(service.storage_faults().is_empty());
}

#[test]
fn a_runtime_reset_outlives_the_recovery_of_the_record() {
    let store = holding(ReservoirRecord::Runtime, b"[100,200,0,0]");
    store.fail_reads(ReservoirRecord::Runtime, true);
    let service = service_on(&store);

    service.reset_runtime(ReservoirChannel::RoValve);
    service.lock().runtime_ms[0] = 3_000;
    store.fail_reads(ReservoirRecord::Runtime, false);
    service.flush_runtime();

    assert_eq!(runtime_seconds(&store), [3, 200, 0, 0]);
}

#[test]
fn damaged_barrel_runtime_is_replaced_by_the_next_flush() {
    let store = holding(ReservoirRecord::Runtime, b"{not json");
    let service = service_on(&store);
    assert_eq!(service.storage_faults()[0].fault, RecordFault::Damaged);

    service.flush_runtime();

    assert_eq!(runtime_seconds(&store), [0; 4]);
    assert!(service.storage_faults().is_empty());
}

#[test]
fn a_stored_runtime_record_is_not_added_twice() {
    let store = Store::default();
    store.store(ReservoirRecord::Runtime, b"[7,0,0,0]").unwrap();
    let service = service_on(&store);

    service.flush_runtime();

    assert_eq!(runtime_seconds(&store), [7, 0, 0, 0]);
}

#[test]
fn an_invalid_barrel_patch_on_an_unreadable_record_is_reported_as_invalid() {
    let store = holding(ReservoirRecord::Settings, &encoded_settings());
    store.fail_reads(ReservoirRecord::Settings, true);
    let service = service_on(&store);

    let refused = service.apply_settings(ReservoirSettingsPatch {
        refill_debounce_s: Some(30),
        ..Default::default()
    });

    assert!(matches!(refused, Err(ReservoirSettingsError::Invalid(_))));
}

#[tokio::test(start_paused = true)]
async fn unreadable_barrel_settings_are_read_back_while_running() {
    let store = holding(ReservoirRecord::Settings, &encoded_settings());
    store.fail_reads(ReservoirRecord::Settings, true);
    let service = service_on(&store);
    store.fail_reads(ReservoirRecord::Settings, false);

    tokio::time::advance(std::time::Duration::from_secs(10)).await;
    service.observe(Observation::idle(None, tokio::time::Instant::now()));

    assert_eq!(service.settings(), STORED_SETTINGS);
}
