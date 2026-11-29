use std::time::Duration;

use tokio::time::Instant;

use super::fixtures::{at, service_on, with_ph, HEALTHY, NOON_IN_JUNE};
use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::application::co2::latch::PhTrip;
use crate::application::co2::Co2Observation;
use crate::domain::co2::{Co2Lockout, Co2Reason, Decision, PhLatch};

const FLOOR: f32 = 6.4;
const TRIP: Duration = Duration::from_secs(60);
const EPOCH: u64 = 1_800_000_000;

const PH_LOW: Decision = Decision {
    open: false,
    reason: Some(Co2Reason::PhLow),
};

fn latched(ph: f32, epoch: Option<u64>) -> Option<PhLatch> {
    Some(PhLatch {
        tripped_at_epoch_s: epoch,
        ph,
    })
}

#[tokio::test(start_paused = true)]
async fn the_trip_fires_only_after_the_full_time_below_the_floor() {
    let mut trip = PhTrip::default();
    let start = Instant::now();

    assert!(!trip.update(Some(6.2), FLOOR, TRIP, start));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 59)));
    assert!(trip.update(Some(6.2), FLOOR, TRIP, at(start, 60)));
}

#[tokio::test(start_paused = true)]
async fn a_reading_inside_the_margin_neither_starts_nor_resets_the_count() {
    let mut trip = PhTrip::default();
    let start = Instant::now();

    assert!(!trip.update(Some(6.42), FLOOR, TRIP, start));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 10)));
    assert!(!trip.update(Some(6.42), FLOOR, TRIP, at(start, 40)));
    assert!(!trip.update(Some(6.39), FLOOR, TRIP, at(start, 69)));
    assert!(trip.update(Some(6.38), FLOOR, TRIP, at(start, 70)));
}

#[tokio::test(start_paused = true)]
async fn a_reading_above_the_margin_restarts_the_count() {
    let mut trip = PhTrip::default();
    let start = Instant::now();
    trip.update(Some(6.2), FLOOR, TRIP, start);

    assert!(!trip.update(Some(6.46), FLOOR, TRIP, at(start, 50)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 60)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 119)));
    assert!(trip.update(Some(6.2), FLOOR, TRIP, at(start, 120)));
}

#[tokio::test(start_paused = true)]
async fn a_stale_reading_pauses_the_count() {
    let mut trip = PhTrip::default();
    let start = Instant::now();
    trip.update(Some(6.2), FLOOR, TRIP, start);

    assert!(!trip.update(None, FLOOR, TRIP, at(start, 30)));
    assert!(!trip.update(None, FLOOR, TRIP, at(start, 100)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 100)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 129)));
    assert!(trip.update(Some(6.2), FLOOR, TRIP, at(start, 130)));
}

#[tokio::test(start_paused = true)]
async fn low_spells_split_by_stale_readings_add_up() {
    let mut trip = PhTrip::default();
    let start = Instant::now();

    assert!(!trip.update(Some(6.2), FLOOR, TRIP, start));
    assert!(!trip.update(None, FLOOR, TRIP, at(start, 50)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 70)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 79)));
    assert!(trip.update(Some(6.2), FLOOR, TRIP, at(start, 80)));
}

#[tokio::test(start_paused = true)]
async fn a_reading_inside_the_margin_does_not_resume_a_paused_count() {
    let mut trip = PhTrip::default();
    let start = Instant::now();
    trip.update(Some(6.2), FLOOR, TRIP, start);
    trip.update(None, FLOOR, TRIP, at(start, 50));

    assert!(!trip.update(Some(6.42), FLOOR, TRIP, at(start, 60)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 100)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 109)));
    assert!(trip.update(Some(6.2), FLOOR, TRIP, at(start, 110)));
}

#[tokio::test(start_paused = true)]
async fn a_reading_above_the_margin_clears_a_paused_count() {
    let mut trip = PhTrip::default();
    let start = Instant::now();
    trip.update(Some(6.2), FLOOR, TRIP, start);
    trip.update(None, FLOOR, TRIP, at(start, 50));
    trip.update(Some(6.46), FLOOR, TRIP, at(start, 60));

    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 70)));
    assert!(!trip.update(Some(6.2), FLOOR, TRIP, at(start, 129)));
    assert!(trip.update(Some(6.2), FLOOR, TRIP, at(start, 130)));
}

#[tokio::test(start_paused = true)]
async fn a_low_ph_held_for_the_trip_time_latches_and_is_persisted() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);
    let start = Instant::now();

    service.sample_ph_for(6.2, start, 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 59), Some(EPOCH + 59));
    assert_eq!(service.status().ph_latch, None);

    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), Some(EPOCH + 60));

    assert_eq!(service.status().ph_latch, latched(6.2, Some(EPOCH + 60)));
    assert_eq!(
        store.lockout(),
        Some(Co2Lockout {
            manual_lock: false,
            ph_latch: latched(6.2, Some(EPOCH + 60)),
        })
    );
    assert_eq!(service.decide(Some(NOON_IN_JUNE), at(start, 60)), PH_LOW);
}

#[tokio::test(start_paused = true)]
async fn a_dip_shorter_than_the_trip_time_does_not_latch() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);
    let start = Instant::now();

    service.sample_ph_for(6.2, start, 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.5)), at(start, 59), Some(EPOCH));
    service.sample_ph_for(6.2, at(start, 61), 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 120), Some(EPOCH));

    assert_eq!(service.status().ph_latch, None);
    assert_eq!(store.lockout(), None);
}

#[tokio::test(start_paused = true)]
async fn noise_around_the_floor_still_latches() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();

    service.sample_ph_for(6.38, start, 20, Some(EPOCH));
    service.sample_ph_for(6.42, at(start, 20), 20, Some(EPOCH + 20));
    service.sample_ph_for(6.39, at(start, 40), 20, Some(EPOCH + 40));
    assert_eq!(service.status().ph_latch, None);

    service.observe_fresh(with_ph(Some(6.38)), at(start, 60), Some(EPOCH + 60));

    assert_eq!(service.status().ph_latch, latched(6.38, Some(EPOCH + 60)));
}

#[tokio::test(start_paused = true)]
async fn a_stale_ph_pauses_the_count() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();

    service.sample_ph_for(6.2, start, 45, Some(EPOCH));
    service.observe_fresh(with_ph(None), at(start, 50), Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 70), Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 79), Some(EPOCH));
    assert_eq!(service.status().ph_latch, None);

    service.observe_fresh(with_ph(Some(6.2)), at(start, 80), Some(EPOCH));
    assert!(service.status().ph_latch.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_late_pass_pauses_the_count_when_the_reading_expired() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 45, Some(EPOCH));
    service.observe(
        Co2Observation {
            conditions: with_ph(Some(6.2)),
            snapshot_valid_until: Some(at(start, 80)),
            ph_valid_until: Some(at(start, 50)),
        },
        at(start, 52),
        Some(EPOCH),
    );

    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 69), Some(EPOCH));
    assert_eq!(service.status().ph_latch, None);

    service.observe_fresh(with_ph(Some(6.2)), at(start, 70), Some(EPOCH));
    assert!(service.status().ph_latch.is_some());
}

#[tokio::test(start_paused = true)]
async fn reaching_the_trip_at_expiry_persists_the_latch_even_after_recovery() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 51, Some(EPOCH));
    service.observe(
        Co2Observation {
            conditions: with_ph(Some(6.2)),
            ph_valid_until: Some(at(start, 60)),
            snapshot_valid_until: Some(at(start, 70)),
        },
        at(start, 60),
        Some(EPOCH + 60),
    );

    assert_eq!(
        store.lockout().unwrap().ph_latch,
        latched(6.2, Some(EPOCH + 60))
    );
    service.observe_fresh(HEALTHY, at(start, 61), Some(EPOCH + 61));
    assert_eq!(service.decide(Some(NOON_IN_JUNE), at(start, 61)), PH_LOW);
}

#[tokio::test(start_paused = true)]
async fn a_recovery_seen_after_expiry_keeps_the_trip_time_and_last_low_ph() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 51, Some(EPOCH));
    service.observe_fresh(HEALTHY, at(start, 64), Some(EPOCH + 64));

    assert_eq!(
        store.lockout().unwrap().ph_latch,
        latched(6.2, Some(EPOCH + 60))
    );
}

#[tokio::test(start_paused = true)]
async fn a_new_low_sample_cannot_hide_a_gap_between_readings() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 46, None);
    service.observe_fresh(with_ph(Some(6.1)), at(start, 65), None);
    service.observe_fresh(with_ph(Some(6.1)), at(start, 69), None);
    assert_eq!(service.status().ph_latch, None);

    service.observe_fresh(with_ph(Some(6.1)), at(start, 70), None);
    assert_eq!(service.status().ph_latch, latched(6.1, None));
}

#[tokio::test(start_paused = true)]
async fn a_latch_tripped_before_sntp_has_no_timestamp() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();

    service.sample_ph_for(6.2, start, 60, None);
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), None);

    assert_eq!(service.status().ph_latch, latched(6.2, None));
}

#[tokio::test(start_paused = true)]
async fn the_latch_keeps_its_first_reading() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), Some(EPOCH + 60));

    service.observe_fresh(with_ph(Some(5.9)), at(start, 120), Some(EPOCH + 120));

    assert_eq!(service.status().ph_latch, latched(6.2, Some(EPOCH + 60)));
}

#[tokio::test(start_paused = true)]
async fn a_failed_latch_write_still_closes_the_valve() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);
    let start = Instant::now();

    service.sample_ph_for(6.2, start, 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), Some(EPOCH + 60));

    assert_eq!(service.status().ph_latch, latched(6.2, Some(EPOCH + 60)));
    assert_eq!(store.lockout(), None);
    assert_eq!(service.decide(Some(NOON_IN_JUNE), at(start, 60)), PH_LOW);
}

#[tokio::test(start_paused = true)]
async fn a_latch_that_missed_nvs_is_written_on_a_later_pass_and_survives_a_restart() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), Some(EPOCH + 60));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 61), Some(EPOCH + 61));
    assert_eq!(service.status().ph_latch, latched(6.2, Some(EPOCH + 60)));
    assert_eq!(store.lockout(), None);

    store.fail_writes(false);
    service.observe_fresh(HEALTHY, at(start, 62), Some(EPOCH + 62));

    assert_eq!(
        store.lockout(),
        Some(Co2Lockout {
            manual_lock: false,
            ph_latch: latched(6.2, Some(EPOCH + 60)),
        })
    );
    let restarted = service_on(&store);
    assert_eq!(restarted.status().ph_latch, latched(6.2, Some(EPOCH + 60)));
    restarted.observe_fresh(HEALTHY, at(start, 63), Some(EPOCH + 63));
    assert_eq!(restarted.decide(Some(NOON_IN_JUNE), at(start, 63)), PH_LOW);
}

#[tokio::test(start_paused = true)]
async fn a_latch_already_in_nvs_is_not_written_again() {
    let store = VolatileCo2Store::default();
    let service = service_on(&store);
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), Some(EPOCH + 60));
    store.put_lockout(Co2Lockout::SAFE);

    service.observe_fresh(with_ph(Some(6.2)), at(start, 61), Some(EPOCH + 61));

    assert_eq!(store.lockout(), Some(Co2Lockout::SAFE));
}

#[tokio::test(start_paused = true)]
async fn a_lock_written_later_carries_the_latch_that_missed_nvs() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), Some(EPOCH + 60));
    store.fail_writes(false);

    service
        .set_lock(true)
        .expect("the store accepts writes again");

    assert_eq!(
        store.lockout(),
        Some(Co2Lockout {
            manual_lock: true,
            ph_latch: latched(6.2, Some(EPOCH + 60)),
        })
    );
    store.put_lockout(Co2Lockout::SAFE);
    service.observe_fresh(with_ph(Some(6.2)), at(start, 61), Some(EPOCH + 61));
    assert_eq!(store.lockout(), Some(Co2Lockout::SAFE));
}

#[tokio::test(start_paused = true)]
async fn clearing_a_latch_that_missed_nvs_leaves_nothing_to_write() {
    let store = VolatileCo2Store::default();
    store.fail_writes(true);
    let service = service_on(&store);
    let start = Instant::now();
    service.sample_ph_for(6.2, start, 59, Some(EPOCH));
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), Some(EPOCH + 60));
    service.observe_fresh(HEALTHY, at(start, 61), Some(EPOCH + 61));
    store.fail_writes(false);

    service.clear_ph_latch().expect("pH is above the floor");

    assert_eq!(store.lockout(), Some(Co2Lockout::default()));
    store.put_lockout(Co2Lockout::SAFE);
    service.observe_fresh(HEALTHY, at(start, 62), Some(EPOCH + 62));
    assert_eq!(store.lockout(), Some(Co2Lockout::SAFE));
}

#[tokio::test(start_paused = true)]
async fn a_latch_from_nvs_closes_the_valve_from_the_start() {
    let store = VolatileCo2Store::default();
    store.put_lockout(Co2Lockout {
        manual_lock: false,
        ph_latch: latched(6.1, Some(EPOCH)),
    });
    let service = service_on(&store);

    service.observe_fresh(HEALTHY, Instant::now(), Some(EPOCH));

    assert_eq!(service.decide(Some(NOON_IN_JUNE), Instant::now()), PH_LOW);
}
