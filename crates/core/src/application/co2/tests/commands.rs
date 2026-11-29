use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use super::fixtures::{at, service_on, with_ph, TestService, HEALTHY, NOON_IN_JUNE};
use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::application::co2::Co2Observation;
use crate::domain::co2::{
    Co2Conditions, Co2Lockout, Co2Mode, Co2OverrideState, Co2Reason, Co2Settings, Co2SettingsPatch,
    Decision, PhLatch,
};
use crate::ports::inbound::{Co2Control, Co2LatchError, Co2OverrideError, Co2SettingsError};
use crate::ports::outbound::Co2StatusSource;

const LATCH: PhLatch = PhLatch {
    tripped_at_epoch_s: Some(1_800_000_000),
    ph: 6.1,
};

fn latched_store() -> VolatileCo2Store {
    let store = VolatileCo2Store::default();
    store.put_lockout(Co2Lockout {
        manual_lock: false,
        ph_latch: Some(LATCH),
    });
    store
}

fn floor(ph_floor: f32) -> Co2SettingsPatch {
    Co2SettingsPatch {
        ph_floor: Some(ph_floor),
        ..Co2SettingsPatch::default()
    }
}

#[tokio::test(start_paused = true)]
async fn a_settings_patch_is_merged_validated_and_persisted() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);

    let applied = service.apply_settings(floor(6.2)).expect("a valid patch");

    assert_eq!(
        applied,
        Co2Settings {
            ph_floor: 6.2,
            ..Co2Settings::DEFAULT
        }
    );
    assert_eq!(service.settings(), applied);
    assert_eq!(store.settings(), Some(applied));
}

#[tokio::test(start_paused = true)]
async fn an_invalid_patch_changes_nothing() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);

    let result = service.apply_settings(floor(9.0));

    assert!(matches!(result, Err(Co2SettingsError::Invalid(_))));
    assert_eq!(service.settings(), Co2Settings::DEFAULT);
    assert_eq!(store.settings(), None);
}

#[tokio::test(start_paused = true)]
async fn a_failed_settings_write_keeps_the_previous_settings() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);

    let result = service.apply_settings(floor(6.2));

    assert!(matches!(result, Err(Co2SettingsError::NotPersisted(_))));
    assert_eq!(service.settings(), Co2Settings::DEFAULT);
}

#[tokio::test(start_paused = true)]
async fn the_manual_lock_is_persisted_and_blocks_co2() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);

    let status = service.set_lock(true).expect("stored");

    assert!(status.manual_lock);
    assert_eq!(status.reason, Some(Co2Reason::ManualLock));
    assert_eq!(
        store.lockout(),
        Some(Co2Lockout {
            manual_lock: true,
            ph_latch: None,
        })
    );
    service.observe_fresh(HEALTHY, Instant::now(), None);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), Instant::now()),
        Decision {
            open: false,
            reason: Some(Co2Reason::ManualLock),
        }
    );
    assert_eq!(
        service.set_override(Co2OverrideState::On, 60),
        Err(Co2OverrideError::Blocked(Co2Reason::ManualLock))
    );
}

#[tokio::test(start_paused = true)]
async fn locking_keeps_an_existing_latch() {
    let store = latched_store();
    let service = service_on(&store);

    service.set_lock(true).unwrap();

    assert_eq!(
        store.lockout(),
        Some(Co2Lockout {
            manual_lock: true,
            ph_latch: Some(LATCH),
        })
    );
}

#[tokio::test(start_paused = true)]
async fn unlocking_is_allowed_under_any_blocker() {
    let store = VolatileCo2Store::default();
    store.put_lockout(Co2Lockout {
        manual_lock: true,
        ph_latch: None,
    });
    let service = service_on(&store);
    service.observe_fresh(
        Co2Conditions {
            leak: true,
            ..HEALTHY
        },
        Instant::now(),
        None,
    );

    let status = service
        .set_lock(false)
        .expect("unlocking is always allowed");

    assert!(!status.manual_lock);
    assert_eq!(store.lockout(), Some(Co2Lockout::default()));
}

#[tokio::test(start_paused = true)]
async fn a_failed_lock_write_still_locks_and_wakes_the_loop() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);
    let signal = service.change_signal();
    service.observe_fresh(HEALTHY, Instant::now(), None);

    assert!(service.set_lock(true).is_err());

    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("a lock held in RAM wakes the loop");
    assert!(service.status().manual_lock);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), Instant::now()),
        Decision {
            open: false,
            reason: Some(Co2Reason::ManualLock),
        }
    );
    assert_eq!(store.lockout(), None);
}

#[tokio::test(start_paused = true)]
async fn a_lock_that_missed_nvs_is_written_on_a_later_pass() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);
    let start = Instant::now();
    assert!(service.set_lock(true).is_err());
    service.observe_fresh(HEALTHY, start, None);
    assert_eq!(store.lockout(), None);

    store.fail_writes(false);
    service.observe_fresh(HEALTHY, at(start, 1), None);

    assert_eq!(
        store.lockout(),
        Some(Co2Lockout {
            manual_lock: true,
            ph_latch: None,
        })
    );
}

#[tokio::test(start_paused = true)]
async fn an_unlock_after_a_lock_that_missed_nvs_is_stored() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);
    assert!(service.set_lock(true).is_err());
    store.fail_writes(false);

    let status = service.set_lock(false).expect("stored");

    assert!(!status.manual_lock);
    assert_eq!(store.lockout(), Some(Co2Lockout::default()));
    store.put_lockout(Co2Lockout::SAFE);
    service.observe_fresh(HEALTHY, Instant::now(), None);
    assert_eq!(store.lockout(), Some(Co2Lockout::SAFE));
}

#[tokio::test(start_paused = true)]
async fn clearing_without_a_latch_returns_the_status() {
    let service = service_on(&VolatileCo2Store::default());

    let status = service.clear_ph_latch().expect("nothing to clear");

    assert_eq!(status.ph_latch, None);
}

#[tokio::test(start_paused = true)]
async fn a_latch_cannot_be_cleared_while_ph_is_below_the_floor() {
    let service = service_on(&latched_store());
    service.observe_fresh(with_ph(Some(6.3)), Instant::now(), None);

    assert_eq!(
        service.clear_ph_latch(),
        Err(Co2LatchError::Blocked(Co2Reason::PhLow))
    );
    assert_eq!(service.status().ph_latch, Some(LATCH));
}

#[tokio::test(start_paused = true)]
async fn a_latch_cannot_be_cleared_without_a_ph_reading() {
    let service = service_on(&latched_store());

    assert_eq!(
        service.clear_ph_latch(),
        Err(Co2LatchError::Blocked(Co2Reason::PhUnavailable))
    );

    service.observe_fresh(with_ph(None), Instant::now(), None);
    assert_eq!(
        service.clear_ph_latch(),
        Err(Co2LatchError::Blocked(Co2Reason::PhUnavailable))
    );
    assert_eq!(service.status().ph_latch, Some(LATCH));
}

#[tokio::test(start_paused = true)]
async fn a_latch_is_kept_when_the_ph_reading_expires_without_a_new_pass() {
    let store = latched_store();
    let service = service_on(&store);
    let now = Instant::now();
    service.observe(
        Co2Observation {
            conditions: HEALTHY,
            snapshot_valid_until: Some(at(now, 60)),
            ph_valid_until: Some(at(now, 10)),
        },
        now,
        None,
    );

    tokio::time::advance(Duration::from_secs(10)).await;

    assert_eq!(
        service.clear_ph_latch(),
        Err(Co2LatchError::Blocked(Co2Reason::PhUnavailable))
    );
    assert_eq!(service.status().ph_latch, Some(LATCH));
    assert_eq!(
        store.lockout().and_then(|lockout| lockout.ph_latch),
        Some(LATCH)
    );
    assert_eq!(service_on(&store).status().ph_latch, Some(LATCH));
}

#[tokio::test(start_paused = true)]
async fn an_on_override_is_refused_when_the_snapshot_expires_without_a_new_pass() {
    let service = service_on(&VolatileCo2Store::default());
    let now = Instant::now();
    service.observe(
        Co2Observation {
            conditions: HEALTHY,
            snapshot_valid_until: Some(at(now, 10)),
            ph_valid_until: Some(at(now, 60)),
        },
        now,
        None,
    );

    tokio::time::advance(Duration::from_secs(10)).await;

    assert_eq!(
        service.set_override(Co2OverrideState::On, 600),
        Err(Co2OverrideError::Blocked(Co2Reason::SnapshotStale))
    );
    let status = service.status();
    assert_eq!(status.mode, Co2Mode::Auto);
    assert_eq!(status.reason, Some(Co2Reason::SnapshotStale));
}

#[tokio::test(start_paused = true)]
async fn a_latch_is_cleared_and_persisted_once_ph_recovers() {
    let store = latched_store();
    let service = service_on(&store);
    service.observe_fresh(HEALTHY, Instant::now(), None);

    let status = service.clear_ph_latch().expect("pH is above the floor");

    assert_eq!(status.ph_latch, None);
    assert_eq!(store.lockout(), Some(Co2Lockout::default()));
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), Instant::now()),
        Decision {
            open: true,
            reason: None,
        }
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_latch_write_keeps_the_latch() {
    let store = latched_store();
    let service = service_on(&store);
    service.observe_fresh(HEALTHY, Instant::now(), None);
    store.fail_writes(true);

    assert!(matches!(
        service.clear_ph_latch(),
        Err(Co2LatchError::NotPersisted(_))
    ));
    assert_eq!(service.status().ph_latch, Some(LATCH));
}

#[tokio::test(start_paused = true)]
async fn clearing_the_latch_restarts_the_ph_count() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();
    service.observe_fresh(with_ph(Some(6.2)), start, None);
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), None);
    assert!(service.status().ph_latch.is_some());

    service.apply_settings(floor(6.0)).unwrap();
    service
        .clear_ph_latch()
        .expect("6.2 is above the lowered floor");
    service.apply_settings(floor(6.4)).unwrap();

    service.observe_fresh(with_ph(Some(6.2)), at(start, 61), None);
    service.observe_fresh(with_ph(Some(6.2)), at(start, 120), None);
    assert_eq!(service.status().ph_latch, None);

    service.observe_fresh(with_ph(Some(6.2)), at(start, 121), None);
    assert!(service.status().ph_latch.is_some());
}

#[tokio::test(start_paused = true)]
async fn commands_wake_the_change_signal() {
    let service = service_on(&latched_store());
    service.observe_fresh(HEALTHY, Instant::now(), None);
    let signal = service.change_signal();

    service.apply_settings(Co2SettingsPatch::default()).unwrap();
    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("apply_settings must notify");

    service.set_lock(true).unwrap();
    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("set_lock must notify");

    service.clear_ph_latch().unwrap();
    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("clear_ph_latch must notify");
}

#[tokio::test(start_paused = true)]
async fn the_service_answers_through_its_ports() {
    let service = service_on(&VolatileCo2Store::default());
    service.observe_fresh(HEALTHY, Instant::now(), None);

    let status = Co2Control::set_override(&service, Co2OverrideState::On, 60).expect("no blocker");

    assert_eq!(status.mode, Co2Mode::ManualOn);
    assert_eq!(Co2Control::status(&*service), status);
    assert_eq!(Co2StatusSource::co2_status(&*service), Some(status));
    assert_eq!(Co2StatusSource::co2_status(&service), Some(status));
    assert_eq!(
        Co2StatusSource::co2_status(&Some(Arc::clone(&service))),
        Some(status)
    );
    assert_eq!(Co2StatusSource::co2_status(&None::<Arc<TestService>>), None);

    Co2Control::clear_override(&service);
    assert_eq!(Co2Control::status(&service).mode, Co2Mode::Auto);
    assert_eq!(Co2Control::settings(&service), Co2Settings::DEFAULT);
}
