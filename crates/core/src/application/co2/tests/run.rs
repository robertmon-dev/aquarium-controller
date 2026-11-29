use std::sync::atomic::Ordering;
use std::time::Duration;

use super::fixtures::{running, NOON_IN_JUNE};
use super::harness::{expect_republish, settle, spawn_loop, spawn_with, FixedClock, EPOCH, TIMING};
use crate::adapters::outbound::memory::VolatilePumpStore;
use crate::application::PumpService;
use crate::domain::co2::{Co2Mode, Co2OverrideState, Co2Reason, Co2SettingsPatch, Co2Window};
use crate::domain::pump::{PumpId, PumpSettings, Supervision};
use crate::ports::inbound::Co2OverrideError;
use crate::ports::outbound::PumpStatusSource;

#[tokio::test(start_paused = true)]
async fn the_first_pass_closes_the_valve_because_the_initial_snapshot_is_not_fresh() {
    let subject = spawn_loop();
    settle().await;

    assert_eq!(subject.valve.writes(), vec![false]);
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::SnapshotStale)
    );
    expect_republish(&subject.republish).await;
}

#[tokio::test(start_paused = true)]
async fn a_new_snapshot_opens_the_valve_inside_the_window() {
    let subject = spawn_loop();
    settle().await;

    subject.send_snapshot();
    settle().await;

    assert_eq!(subject.valve.writes(), vec![false, true]);
    let status = subject.service.status();
    assert!(status.open);
    assert_eq!(status.reason, None);
    assert_eq!(
        status.window,
        Some(Co2Window {
            opens_at_min: 210,
            closes_at_min: 1190,
        })
    );
}

#[tokio::test(start_paused = true)]
async fn a_new_ph_sample_wakes_the_loop() {
    let subject = spawn_with(None);
    settle().await;
    subject.send_snapshot();
    settle().await;

    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::PhUnavailable)
    );
    assert!(!subject.valve.is_open());

    subject.send_ph(6.8);
    settle().await;

    assert!(subject.valve.is_open());
}

#[tokio::test(start_paused = true)]
async fn snapshots_that_stop_arriving_close_the_valve() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    for _ in 0..4 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        subject.send_ph(6.8);
    }
    settle().await;
    assert!(subject.valve.is_open());

    for _ in 0..2 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        subject.send_ph(6.8);
    }
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::SnapshotStale)
    );
}

#[tokio::test(start_paused = true)]
async fn an_old_ph_sample_closes_the_valve_while_snapshots_keep_coming() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    for _ in 0..6 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        subject.send_snapshot();
    }
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::PhUnavailable)
    );
}

#[tokio::test(start_paused = true)]
async fn a_single_failed_ph_read_keeps_the_last_good_reading() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    tokio::time::sleep(Duration::from_secs(2)).await;
    subject.send_failed_ph();
    subject.send_snapshot();
    settle().await;
    assert!(subject.valve.is_open());

    tokio::time::sleep(Duration::from_secs(2)).await;
    subject.feed(6.8);
    settle().await;

    assert!(subject.valve.is_open());
    assert_eq!(subject.service.status().reason, None);
}

#[tokio::test(start_paused = true)]
async fn failed_ph_reads_for_longer_than_ph_stale_close_the_valve() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    for _ in 0..6 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        subject.send_failed_ph();
        subject.send_snapshot();
    }
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::PhUnavailable)
    );
}

#[tokio::test(start_paused = true)]
async fn a_single_implausible_ph_sample_keeps_the_last_good_reading() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    tokio::time::sleep(Duration::from_secs(2)).await;
    subject.feed(99.0);
    settle().await;
    assert!(subject.valve.is_open());

    tokio::time::sleep(Duration::from_secs(2)).await;
    subject.feed(6.8);
    settle().await;

    assert!(subject.valve.is_open());
    assert_eq!(subject.service.status().reason, None);
}

#[tokio::test(start_paused = true)]
async fn implausible_ph_samples_for_longer_than_ph_stale_close_the_valve() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    for ph in [99.0, 99.0, -0.1, 14.1, f32::NAN, f32::INFINITY] {
        tokio::time::sleep(Duration::from_secs(2)).await;
        subject.feed(ph);
    }
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::PhUnavailable)
    );
}

#[tokio::test(start_paused = true)]
async fn an_override_ends_on_time_without_a_new_snapshot() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    tokio::time::sleep(Duration::from_millis(500)).await;
    subject
        .service
        .set_override(Co2OverrideState::Off, 3)
        .unwrap();
    settle().await;
    assert!(!subject.valve.is_open());
    assert_eq!(subject.service.status().reason, Some(Co2Reason::ManualOff));

    tokio::time::sleep(Duration::from_millis(3_001)).await;
    settle().await;

    assert!(subject.valve.is_open());
    assert_eq!(subject.service.status().mode, Co2Mode::Auto);
}

#[tokio::test(start_paused = true)]
async fn an_api_change_wakes_the_loop_and_requests_a_republish() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    expect_republish(&subject.republish).await;

    subject.service.set_lock(true).unwrap();
    expect_republish(&subject.republish).await;

    assert!(!subject.valve.is_open());
    assert_eq!(subject.service.status().reason, Some(Co2Reason::ManualLock));

    subject
        .service
        .apply_settings(Co2SettingsPatch::default())
        .unwrap();
    expect_republish(&subject.republish).await;
}

#[tokio::test(start_paused = true)]
async fn an_unchanged_snapshot_does_not_request_a_republish() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    expect_republish(&subject.republish).await;

    subject.send_snapshot();
    settle().await;

    let quiet =
        tokio::time::timeout(Duration::from_millis(500), subject.republish.notified()).await;
    assert!(
        quiet.is_err(),
        "a republish here would feed back into the loop"
    );
}

#[tokio::test(start_paused = true)]
async fn the_heartbeat_grows_every_stale_check_without_snapshots_or_ph() {
    let subject = spawn_with(None);
    settle().await;
    let mut last = subject.heartbeat.load(Ordering::Relaxed);

    for _ in 0..5 {
        tokio::time::sleep(TIMING.stale_check).await;
        settle().await;

        let now = subject.heartbeat.load(Ordering::Relaxed);
        assert!(now > last, "every stale_check tick must beat");
        last = now;
    }
}

#[tokio::test(start_paused = true)]
async fn a_closed_snapshot_channel_closes_the_valve() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    drop(subject.snapshots);
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::SnapshotStale)
    );
}

#[tokio::test(start_paused = true)]
async fn a_low_ph_trips_the_latch_inside_the_loop_despite_failed_reads() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.2);
    settle().await;
    assert!(subject.valve.is_open());

    for round in 0..31 {
        tokio::time::sleep(Duration::from_secs(2)).await;

        if round % 2 == 0 {
            subject.send_failed_ph();
            subject.send_snapshot();
        } else {
            subject.feed(6.2);
        }
    }
    settle().await;

    let status = subject.service.status();
    assert!(!subject.valve.is_open());
    assert_eq!(status.reason, Some(Co2Reason::PhLow));
    assert_eq!(status.ph_latch.map(|latch| latch.ph), Some(6.2));
    assert_eq!(
        status.ph_latch.and_then(|latch| latch.tripped_at_epoch_s),
        Some(EPOCH)
    );
}

#[tokio::test(start_paused = true)]
async fn a_snapshot_without_flood_probes_keeps_the_valve_closed() {
    let subject = spawn_loop();
    settle().await;
    subject.feed(6.8);
    settle().await;
    assert!(subject.valve.is_open());

    let mut snapshot = running();
    snapshot.flood.probes = None;
    subject.snapshots.send_replace(snapshot);
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::FloodUnavailable)
    );
    assert_eq!(
        subject.service.set_override(Co2OverrideState::On, 600),
        Err(Co2OverrideError::Blocked(Co2Reason::FloodUnavailable))
    );

    subject.send_snapshot();
    settle().await;

    assert!(subject.valve.is_open());
}

#[tokio::test(start_paused = true)]
async fn pumps_without_supervision_keep_the_valve_closed() {
    let pumps = PumpService::new(
        PumpSettings::DEFAULT,
        VolatilePumpStore::default(),
        FixedClock(NOON_IN_JUNE),
        None,
    );
    let subject = spawn_loop();
    settle().await;

    let mut snapshot = running();
    snapshot.pumps = pumps.pump_telemetry();
    assert!(snapshot.pumps.return_pump);
    assert_eq!(snapshot.pumps.supervision, Supervision::Off);
    subject.snapshots.send_replace(snapshot.clone());
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(
        subject.service.status().reason,
        Some(Co2Reason::PumpsUnsupervised)
    );
    assert_eq!(
        subject.service.set_override(Co2OverrideState::On, 600),
        Err(Co2OverrideError::Blocked(Co2Reason::PumpsUnsupervised))
    );

    pumps.set_supervision(Supervision::Active);
    snapshot.pumps = pumps.pump_telemetry();
    subject.snapshots.send_replace(snapshot.clone());
    settle().await;

    assert!(!subject.valve.is_open());
    assert_eq!(subject.service.status().reason, Some(Co2Reason::ReturnOff));

    pumps.record(PumpId::Return, true, None, None);
    snapshot.pumps = pumps.pump_telemetry();
    subject.snapshots.send_replace(snapshot);
    settle().await;

    assert!(subject.valve.is_open());
}
