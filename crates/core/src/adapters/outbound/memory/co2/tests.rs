use super::VolatileCo2Store;
use crate::domain::co2::{Co2Lockout, Co2Settings, PhLatch};
use crate::ports::outbound::Co2Persistence;

#[test]
fn an_empty_store_holds_no_records() {
    let store = VolatileCo2Store::default();

    assert_eq!(store.load_settings(), Ok(None));
    assert_eq!(store.load_lockout(), Ok(None));
}

#[test]
fn records_written_through_one_clone_are_read_through_another() {
    let store = VolatileCo2Store::default();
    let writer = store.clone();
    let lockout = Co2Lockout {
        manual_lock: true,
        ph_latch: Some(PhLatch {
            tripped_at_epoch_s: None,
            ph: 6.1,
        }),
    };

    writer.store_settings(&Co2Settings::DEFAULT).unwrap();
    writer.store_lockout(&lockout).unwrap();

    assert_eq!(store.load_settings(), Ok(Some(Co2Settings::DEFAULT)));
    assert_eq!(store.load_lockout(), Ok(Some(lockout)));
    assert_eq!(store.settings(), Some(Co2Settings::DEFAULT));
    assert_eq!(store.lockout(), Some(lockout));
}

#[test]
fn a_settings_read_failure_leaves_the_lockout_readable() {
    let store = VolatileCo2Store::default();
    store.put_settings(Co2Settings::DEFAULT);
    store.put_lockout(Co2Lockout::SAFE);
    store.fail_settings_reads(true);

    assert!(store.load_settings().is_err());
    assert_eq!(store.load_lockout(), Ok(Some(Co2Lockout::SAFE)));
    assert!(store.store_settings(&Co2Settings::DEFAULT).is_ok());

    store.fail_settings_reads(false);
    assert_eq!(store.load_settings(), Ok(Some(Co2Settings::DEFAULT)));
}

#[test]
fn injected_failures_refuse_reads_and_writes_without_losing_records() {
    let store = VolatileCo2Store::default();
    store.put_lockout(Co2Lockout::default());
    store.fail_reads(true);
    store.fail_writes(true);

    assert!(store.load_settings().is_err());
    assert!(store.load_lockout().is_err());
    assert!(store.store_settings(&Co2Settings::DEFAULT).is_err());
    assert!(store.store_lockout(&Co2Lockout::SAFE).is_err());

    store.fail_reads(false);
    assert_eq!(store.load_lockout(), Ok(Some(Co2Lockout::default())));
    assert_eq!(store.load_settings(), Ok(None));
}
