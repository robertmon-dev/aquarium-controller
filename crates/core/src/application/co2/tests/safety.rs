use std::sync::atomic::Ordering;
use std::time::Duration;

use super::fixtures::{running, NIGHT_IN_JUNE};
use super::harness::{expect_republish, settle, spawn_at, spawn_loop, TIMING};
use crate::domain::co2::{Co2Fault, Co2Mode, Co2OverrideState, Co2Reason};
use crate::ports::inbound::Co2OverrideError;

#[tokio::test(start_paused = true)]
async fn a_closed_ph_channel_closes_the_valve_once_the_last_reading_expires() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    drop(subject.ph);
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        subject.snapshots.send_replace(running());
    }
    settle().await;
    assert!(subject.valve.is_open());

    tokio::time::sleep(Duration::from_secs(2)).await;
    subject.snapshots.send_replace(running());
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::PhUnavailable)
    );

    let mut last = subject.heartbeat.load(Ordering::Relaxed);
    for _ in 0..3 {
        tokio::time::sleep(TIMING.stale_check).await;
        settle().await;

        let now = subject.heartbeat.load(Ordering::Relaxed);
        assert!(now > last, "the loop must keep beating without pH");
        last = now;
    }
    assert!(!subject.valve.is_open());
}

#[tokio::test(start_paused = true)]
async fn a_refused_close_is_retried_by_the_loop_until_the_valve_closes() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    subject.valve.refuse_close(true);
    subject.service.set_lock(true).unwrap();
    settle().await;

    let status = subject.service.status();
    assert!(subject.valve.is_open());
    assert!(status.open);
    assert_eq!(status.reason, Some(Co2Reason::ManualLock));
    assert_eq!(status.fault, Some(Co2Fault::OutputError));
    assert_eq!(subject.valve.writes(), vec![false, true, false]);

    tokio::time::sleep(TIMING.stale_check).await;
    settle().await;
    assert_eq!(subject.valve.writes(), vec![false, true, false, false]);
    assert!(subject.service.status().open);

    subject.valve.refuse_close(false);
    subject.forget_republish().await;
    tokio::time::sleep(TIMING.stale_check).await;
    settle().await;

    let status = subject.service.status();
    assert!(!subject.valve.is_open());
    assert!(!status.open);
    assert_eq!(status.reason, Some(Co2Reason::ManualLock));
    assert_eq!(status.fault, None);
    expect_republish(&subject.republish).await;
}

#[tokio::test(start_paused = true)]
async fn a_latch_tripping_under_an_on_override_closes_the_valve_for_good() {
    let subject = spawn_at(NIGHT_IN_JUNE);
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::OutsideWindow)
    );
    subject
        .service
        .set_override(Co2OverrideState::On, 600)
        .unwrap();
    settle().await;
    assert!(subject.valve.is_open());

    subject.feed(6.2);
    settle().await;
    for _ in 0..29 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        subject.feed(6.2);
    }
    settle().await;
    assert!(subject.valve.is_open());
    assert_eq!(subject.service.status().ph_latch, None);

    tokio::time::sleep(Duration::from_secs(2)).await;
    subject.feed(6.2);
    settle().await;

    let status = subject.service.status();
    assert!(!subject.valve.is_open());
    assert!(!status.open);
    assert_eq!(status.reason, Some(Co2Reason::PhLow));
    assert_eq!(status.mode, Co2Mode::ManualOn);
    assert_eq!(status.ph_latch.map(|latch| latch.ph), Some(6.2));
    assert_eq!(
        subject.store.lockout().and_then(|lockout| lockout.ph_latch),
        status.ph_latch
    );

    tokio::time::sleep(Duration::from_secs(2)).await;
    subject.feed(6.8);
    settle().await;

    let status = subject.service.status();
    assert!(!subject.valve.is_open());
    assert_eq!(status.reason, Some(Co2Reason::PhLow));
    assert_eq!(status.mode, Co2Mode::ManualOn);
    assert_eq!(
        subject.service.set_override(Co2OverrideState::On, 600),
        Err(Co2OverrideError::Blocked(Co2Reason::PhLow))
    );
    assert_eq!(subject.valve.writes(), vec![false, true, false]);
}
