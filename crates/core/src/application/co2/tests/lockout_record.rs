use tokio::time::Instant;

use super::fixtures::{at, service_on, with_ph, HEALTHY, NOON_IN_JUNE};
use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::domain::co2::{Co2Lockout, Co2Reason, Decision, PhLatch};
use crate::domain::storage::{RecordFault, StorageFault};
use crate::ports::inbound::Co2LatchError;
use crate::ports::outbound::StorageFaultSource;

const STORED_LATCH: PhLatch = PhLatch {
    tripped_at_epoch_s: Some(1_800_000_000),
    ph: 6.2,
};

const LATCHED: Co2Lockout = Co2Lockout {
    manual_lock: false,
    ph_latch: Some(STORED_LATCH),
};

fn closed(reason: Co2Reason) -> Decision {
    Decision {
        open: false,
        reason: Some(reason),
    }
}

fn latched_store_unreadable_at_boot() -> VolatileCo2Store {
    let store = VolatileCo2Store::default();
    store.put_lockout(LATCHED);
    store.fail_lockout_reads(true);
    store
}

#[tokio::test(start_paused = true)]
async fn an_unlock_after_an_unreadable_boot_keeps_the_stored_ph_latch() {
    let store = latched_store_unreadable_at_boot();
    let service = service_on(&store);
    assert!(service.status().manual_lock);
    assert_eq!(
        service.storage_faults(),
        [StorageFault {
            record: "co2_lockout",
            fault: RecordFault::Unreadable,
        }]
    );
    store.fail_lockout_reads(false);

    let status = service.set_lock(false).expect("the record reads again");
    assert!(service.storage_faults().is_empty());

    assert!(!status.manual_lock);
    assert_eq!(status.ph_latch, Some(STORED_LATCH));
    assert_eq!(store.lockout(), Some(LATCHED));
    service.observe_fresh(with_ph(Some(6.2)), Instant::now(), None);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), Instant::now()),
        closed(Co2Reason::PhLow)
    );
}

#[tokio::test(start_paused = true)]
async fn an_unlock_is_refused_while_the_record_stays_unreadable() {
    let store = latched_store_unreadable_at_boot();
    let service = service_on(&store);

    assert!(service.set_lock(false).is_err());

    assert!(service.status().manual_lock);
    assert_eq!(store.lockout(), Some(LATCHED));
}

#[tokio::test(start_paused = true)]
async fn a_damaged_record_can_be_overwritten_by_an_unlock() {
    let store = VolatileCo2Store::default();
    store.damage_lockout(true);
    let service = service_on(&store);
    assert!(service.status().manual_lock);

    let status = service
        .set_lock(false)
        .expect("a damaged record is replaced");

    assert!(!status.manual_lock);
    assert_eq!(store.lockout(), Some(Co2Lockout::default()));
}

#[tokio::test(start_paused = true)]
async fn a_latch_cleared_after_an_unreadable_boot_checks_the_stored_latch_first() {
    let store = latched_store_unreadable_at_boot();
    let service = service_on(&store);
    service.observe_fresh(with_ph(Some(6.2)), Instant::now(), None);
    store.fail_lockout_reads(false);

    assert_eq!(
        service.clear_ph_latch(),
        Err(Co2LatchError::Blocked(Co2Reason::PhLow))
    );
    assert_eq!(service.status().ph_latch, Some(STORED_LATCH));
    assert_eq!(store.lockout(), Some(LATCHED));
}

#[tokio::test(start_paused = true)]
async fn a_latch_written_after_an_unreadable_boot_keeps_the_stored_reading() {
    let store = latched_store_unreadable_at_boot();
    let service = service_on(&store);
    let start = Instant::now();
    service.sample_ph_for(6.1, start, 60, None);
    store.fail_lockout_reads(false);

    service.observe_fresh(with_ph(Some(6.1)), at(start, 60), None);

    assert_eq!(
        store.lockout(),
        Some(Co2Lockout {
            manual_lock: true,
            ph_latch: Some(STORED_LATCH),
        })
    );
}

#[tokio::test(start_paused = true)]
async fn locking_the_forced_lock_again_is_retried_until_stored() {
    let store = VolatileCo2Store::default();
    store.fail_settings_reads(true);
    let service = service_on(&store);
    assert!(service.status().manual_lock);
    store.fail_settings_reads(false);
    store.fail_writes(true);

    assert!(service.set_lock(true).is_err());

    store.fail_writes(false);
    service.observe_fresh(HEALTHY, Instant::now(), None);
    assert_eq!(
        store.lockout(),
        Some(Co2Lockout {
            manual_lock: true,
            ph_latch: None,
        })
    );
    assert!(service_on(&store).status().manual_lock);
}

#[tokio::test(start_paused = true)]
async fn a_stored_lockout_is_reported_as_saved() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);
    assert!(!service.status().lockout_unsaved);

    service.set_lock(true).expect("stored");

    assert!(!service.status().lockout_unsaved);
}

#[tokio::test(start_paused = true)]
async fn a_lock_that_missed_nvs_is_reported_unsaved_until_the_retry_stores_it() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);

    assert!(service.set_lock(true).is_err());
    assert!(service.status().lockout_unsaved);

    store.fail_writes(false);
    service.observe_fresh(HEALTHY, Instant::now(), None);
    assert!(!service.status().lockout_unsaved);
}

#[tokio::test(start_paused = true)]
async fn locks_that_live_only_in_ram_are_reported_unsaved() {
    let unreadable = latched_store_unreadable_at_boot();
    assert!(service_on(&unreadable).status().lockout_unsaved);

    let forced = VolatileCo2Store::default();
    forced.fail_settings_reads(true);
    assert!(service_on(&forced).status().lockout_unsaved);
}
