use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::pump::fixtures::*;
use crate::application::pump::{stored_drained, PumpService};
use crate::domain::pump::PumpSettings;
use crate::ports::outbound::{PumpRecord, PumpStore, RecordError};

#[tokio::test(start_paused = true)]
async fn missing_record_is_not_drained() {
    let store = Arc::new(VolatilePumpStore::default());

    let service = service_on(&store, TestClock::synced(EPOCH));

    assert!(!service.system_drained());
}

#[tokio::test(start_paused = true)]
async fn stored_true_loads_drained() {
    let store = Arc::new(VolatilePumpStore::default());
    store.put(PumpRecord::Drained, b"true".to_vec());

    let service = service_on(&store, TestClock::synced(EPOCH));

    assert!(service.system_drained());
}

#[tokio::test(start_paused = true)]
async fn unreadable_record_counts_as_drained() {
    let unreadable = Arc::new(VolatilePumpStore::default());
    unreadable.put(PumpRecord::Drained, b"false".to_vec());
    unreadable.fail_reads(PumpRecord::Drained, true);
    let damaged = Arc::new(VolatilePumpStore::default());
    damaged.put(PumpRecord::Drained, b"not json".to_vec());

    assert!(service_on(&unreadable, TestClock::synced(EPOCH)).system_drained());
    assert!(service_on(&damaged, TestClock::synced(EPOCH)).system_drained());
}

#[tokio::test(start_paused = true)]
async fn set_drained_persists_before_returning() {
    let store = Arc::new(VolatilePumpStore::default());
    let service = service_on(&store, TestClock::synced(EPOCH));

    assert_eq!(service.set_drained(true), Ok(()));

    assert!(service.system_drained());
    assert_eq!(
        store.get(PumpRecord::Drained).as_deref(),
        Some(&b"true"[..])
    );
}

#[tokio::test(start_paused = true)]
async fn clear_drained_erases_record() {
    let store = Arc::new(VolatilePumpStore::default());
    let service = service_on(&store, TestClock::synced(EPOCH));
    service.set_drained(true).expect("stored");

    assert_eq!(service.set_drained(false), Ok(()));

    assert!(!service.system_drained());
    assert!(store.get(PumpRecord::Drained).is_none());
}

#[derive(Default)]
struct RefusingStore {
    inner: VolatilePumpStore,
    refuse: AtomicBool,
}

impl PumpStore for RefusingStore {
    fn load(&self, record: PumpRecord) -> Result<Option<Vec<u8>>, RecordError> {
        self.inner.load(record)
    }

    fn store(&self, record: PumpRecord, bytes: &[u8]) -> Result<(), &'static str> {
        if self.refuse.load(Ordering::Relaxed) {
            return Err("flash refused the write");
        }
        self.inner.store(record, bytes)
    }

    fn erase(&self, record: PumpRecord) -> Result<(), &'static str> {
        if self.refuse.load(Ordering::Relaxed) {
            return Err("flash refused the erase");
        }
        self.inner.erase(record)
    }
}

fn refusing() -> (
    Arc<RefusingStore>,
    PumpService<Arc<RefusingStore>, Arc<TestClock>>,
) {
    let store = Arc::new(RefusingStore::default());
    let service = PumpService::new(
        PumpSettings::DEFAULT,
        Arc::clone(&store),
        TestClock::synced(EPOCH),
        None,
    );
    (store, service)
}

#[tokio::test(start_paused = true)]
async fn failed_write_keeps_drained_true_in_memory() {
    let (store, service) = refusing();
    store.refuse.store(true, Ordering::Relaxed);

    assert!(service.set_drained(true).is_err());
    assert!(service.system_drained());

    store.refuse.store(false, Ordering::Relaxed);
    service.persist_pending();
    assert_eq!(
        store.inner.get(PumpRecord::Drained).as_deref(),
        Some(&b"true"[..])
    );
}

#[tokio::test(start_paused = true)]
async fn failed_erase_keeps_drained_true() {
    let (store, service) = refusing();
    service.set_drained(true).expect("stored");
    store.refuse.store(true, Ordering::Relaxed);

    assert!(service.set_drained(false).is_err());
    assert!(service.system_drained());
}

#[tokio::test(start_paused = true)]
async fn set_drained_on_an_unread_record_fails_but_stays_drained_and_pending() {
    let store = Arc::new(VolatilePumpStore::default());
    store.fail_reads(PumpRecord::Drained, true);
    let service = service_on(&store, TestClock::synced(EPOCH));

    assert!(service.set_drained(true).is_err());

    assert!(service.system_drained());
    assert!(service.lock().pending.drained);
}

#[tokio::test(start_paused = true)]
async fn an_unread_record_that_reads_back_true_stays_drained() {
    let store = Arc::new(VolatilePumpStore::default());
    store.put(PumpRecord::Drained, b"true".to_vec());
    store.fail_reads(PumpRecord::Drained, true);
    let service = service_on(&store, TestClock::synced(EPOCH));
    assert!(service.system_drained());

    store.fail_reads(PumpRecord::Drained, false);
    service.persist_pending();

    assert!(service.system_drained());
}

#[tokio::test(start_paused = true)]
async fn an_unread_record_that_reads_back_missing_makes_the_fallback_durable() {
    let store = Arc::new(VolatilePumpStore::default());
    store.fail_reads(PumpRecord::Drained, true);
    let service = service_on(&store, TestClock::synced(EPOCH));
    assert!(service.system_drained());

    store.fail_reads(PumpRecord::Drained, false);
    service.persist_pending();

    assert!(service.system_drained());
    assert_eq!(
        store.get(PumpRecord::Drained).as_deref(),
        Some(&b"true"[..])
    );
}

#[tokio::test(start_paused = true)]
async fn the_drained_feed_follows_the_flag() {
    let store = Arc::new(VolatilePumpStore::default());
    store.put(PumpRecord::Drained, b"true".to_vec());
    let service = service_on(&store, TestClock::synced(EPOCH));
    let feed = service.drained_feed();
    assert!(feed.get());

    service.set_drained(false).unwrap();
    assert!(!feed.get());

    service.set_drained(true).unwrap();
    assert!(feed.get());
}

#[test]
fn the_startup_hold_follows_the_stored_drained_record() {
    let store = VolatilePumpStore::default();
    assert!(!stored_drained(&store));

    store.put(PumpRecord::Drained, b"true".to_vec());
    assert!(stored_drained(&store));
    store.put(PumpRecord::Drained, b"false".to_vec());
    assert!(!stored_drained(&store));
    store.put(PumpRecord::Drained, b"not json".to_vec());
    assert!(stored_drained(&store));
    store.put(PumpRecord::Drained, b"false".to_vec());
    store.fail_reads(PumpRecord::Drained, true);
    assert!(stored_drained(&store));
}
