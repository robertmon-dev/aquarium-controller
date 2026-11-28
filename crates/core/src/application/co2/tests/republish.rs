use std::time::Duration;

use tokio::time::Instant;

use super::fixtures::{at, service_on, with_ph};
use super::harness::{expect_quiet, expect_republish, settle, spawn_loop};
use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::domain::co2::{Co2Mode, Co2OverrideState, Co2Reason, Co2Window};

const LOCKED: Option<Co2Reason> = Some(Co2Reason::ManualLock);

const JUNE: Co2Window = Co2Window {
    opens_at_min: 210,
    closes_at_min: 1190,
};

#[tokio::test(start_paused = true)]
async fn a_new_window_alone_counts_as_a_change() {
    let service = service_on(&VolatileCo2Store::default());
    let now = Instant::now();
    service.record(false, LOCKED, None, None, now);

    assert!(service.record(false, LOCKED, None, Some(JUNE), now));
    assert!(!service.record(false, LOCKED, None, Some(JUNE), now));
}

#[tokio::test(start_paused = true)]
async fn an_expired_override_alone_counts_as_a_change() {
    let service = service_on(&VolatileCo2Store::default());
    service.set_override(Co2OverrideState::Off, 60).unwrap();
    service.record(false, LOCKED, None, None, Instant::now());
    assert!(!service.record(false, LOCKED, None, None, Instant::now()));

    tokio::time::advance(Duration::from_secs(60)).await;

    assert!(service.record(false, LOCKED, None, None, Instant::now()));
    assert!(!service.record(false, LOCKED, None, None, Instant::now()));
}

#[tokio::test(start_paused = true)]
async fn a_new_override_alone_counts_as_a_change() {
    let service = service_on(&VolatileCo2Store::default());
    service.record(false, LOCKED, None, None, Instant::now());

    service.set_override(Co2OverrideState::Off, 60).unwrap();

    assert!(service.record(false, LOCKED, None, None, Instant::now()));
    assert!(!service.record(false, LOCKED, None, None, Instant::now()));
}

#[tokio::test(start_paused = true)]
async fn a_tripped_latch_alone_counts_as_a_change() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();
    service.observe_fresh(with_ph(Some(6.2)), start, None);
    service.record(false, LOCKED, None, None, start);

    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), None);

    assert!(service.record(false, LOCKED, None, None, at(start, 60)));
    assert!(!service.record(false, LOCKED, None, None, at(start, 60)));
}

#[tokio::test(start_paused = true)]
async fn a_cleared_latch_alone_counts_as_a_change() {
    let service = service_on(&VolatileCo2Store::default());
    let start = Instant::now();
    service.observe_fresh(with_ph(Some(6.2)), start, None);
    service.observe_fresh(with_ph(Some(6.2)), at(start, 60), None);
    service.observe_fresh(with_ph(Some(6.8)), at(start, 61), None);
    service.record(false, LOCKED, None, None, start);

    service.clear_ph_latch().expect("pH is above the floor");

    assert!(service.record(false, LOCKED, None, None, start));
    assert!(!service.record(false, LOCKED, None, None, start));
}

#[tokio::test(start_paused = true)]
async fn an_on_override_that_expires_inside_the_window_requests_a_republish() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    subject
        .service
        .set_override(Co2OverrideState::On, 3)
        .unwrap();
    subject.forget_republish().await;
    assert!(subject.valve.is_open());

    tokio::time::sleep(Duration::from_millis(3_001)).await;

    expect_republish(&subject.republish).await;
    assert_eq!(subject.valve.writes(), vec![false, true]);
    assert_eq!(subject.service.status().mode, Co2Mode::Auto);

    subject.send_snapshot();
    settle().await;
    expect_quiet(&subject.republish).await;
}

#[tokio::test(start_paused = true)]
async fn an_off_override_that_expires_under_the_manual_lock_requests_a_republish() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    subject.service.set_lock(true).unwrap();
    settle().await;
    subject
        .service
        .set_override(Co2OverrideState::Off, 3)
        .unwrap();
    subject.forget_republish().await;
    assert_eq!(subject.service.status().reason, Some(Co2Reason::ManualLock));

    tokio::time::sleep(Duration::from_millis(3_001)).await;

    expect_republish(&subject.republish).await;
    assert_eq!(subject.valve.writes(), vec![false]);
    assert_eq!(subject.service.status().reason, Some(Co2Reason::ManualLock));

    subject.send_snapshot();
    settle().await;
    expect_quiet(&subject.republish).await;
}

#[tokio::test(start_paused = true)]
async fn a_latch_tripping_under_the_manual_lock_requests_a_republish() {
    let subject = spawn_loop();
    settle().await;
    subject.service.set_lock(true).unwrap();
    subject.feed(6.2);
    settle().await;

    for _ in 0..29 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        subject.feed(6.2);
    }
    subject.forget_republish().await;
    assert_eq!(subject.service.status().ph_latch, None);

    tokio::time::sleep(Duration::from_secs(2)).await;
    subject.feed(6.2);

    expect_republish(&subject.republish).await;
    let status = subject.service.status();
    assert!(status.ph_latch.is_some());
    assert_eq!(status.reason, Some(Co2Reason::ManualLock));
    assert_eq!(subject.valve.writes(), vec![false]);

    subject.send_snapshot();
    settle().await;
    expect_quiet(&subject.republish).await;
}
