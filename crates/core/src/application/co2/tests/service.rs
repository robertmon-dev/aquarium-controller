use std::time::Duration;

use tokio::time::Instant;

use super::fixtures::{at, service_on, with_ph, HEALTHY, NIGHT_IN_JUNE, NOON_IN_JUNE};
use crate::adapters::outbound::memory::VolatileCo2Store;
use crate::application::co2::Co2Observation;
use crate::application::co2::Co2Service;
use crate::application::drained::DrainedFeed;
use crate::domain::co2::{
    Co2Conditions, Co2Fault, Co2Lockout, Co2Mode, Co2OverrideState, Co2Reason, Co2Settings,
    Co2SettingsPatch, Co2Window, Decision, PhLatch, MAX_OVERRIDE_S,
};
use crate::ports::inbound::{Co2OverrideError, Co2SettingsError};

const JUNE: Co2Window = Co2Window {
    opens_at_min: 210,
    closes_at_min: 1190,
};

const OPEN: Decision = Decision {
    open: true,
    reason: None,
};

fn closed(reason: Co2Reason) -> Decision {
    Decision {
        open: false,
        reason: Some(reason),
    }
}

const STORED_SETTINGS: Co2Settings = Co2Settings {
    open_before_sunrise_min: 30,
    ..Co2Settings::DEFAULT
};

fn later_close() -> Co2SettingsPatch {
    Co2SettingsPatch {
        close_before_sunset_min: Some(90),
        ..Co2SettingsPatch::default()
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_stored_means_the_defaults_and_no_lockout() {
    let service = service_on(&VolatileCo2Store::default());

    assert_eq!(service.settings(), Co2Settings::DEFAULT);
    let status = service.status();
    assert!(!status.manual_lock);
    assert_eq!(status.ph_latch, None);
}

#[tokio::test(start_paused = true)]
async fn stored_settings_and_lockout_win_over_the_defaults() {
    let store = VolatileCo2Store::default();
    let settings = Co2Settings {
        open_before_sunrise_min: 30,
        ..Co2Settings::DEFAULT
    };
    let latch = PhLatch {
        tripped_at_epoch_s: Some(1_800_000_000),
        ph: 6.2,
    };
    store.put_settings(settings);
    store.put_lockout(Co2Lockout {
        manual_lock: true,
        ph_latch: Some(latch),
    });

    let service = service_on(&store);

    assert_eq!(service.settings(), settings);
    let status = service.status();
    assert!(status.manual_lock);
    assert_eq!(status.ph_latch, Some(latch));
}

#[tokio::test(start_paused = true)]
async fn stored_settings_that_fail_validation_start_on_the_defaults_manually_locked() {
    let store = VolatileCo2Store::default();
    store.put_settings(Co2Settings {
        ph_floor: 9.0,
        ..Co2Settings::DEFAULT
    });
    store.put_lockout(Co2Lockout::default());

    let service = service_on(&store);

    assert_eq!(service.settings(), Co2Settings::DEFAULT);
    assert!(service.status().manual_lock);
    assert_eq!(store.lockout(), Some(Co2Lockout::default()));
}

#[tokio::test(start_paused = true)]
async fn unreadable_settings_start_on_the_defaults_manually_locked_without_writing_nvs() {
    let store = VolatileCo2Store::default();
    store.put_settings(Co2Settings {
        open_before_sunrise_min: 30,
        ..Co2Settings::DEFAULT
    });
    store.put_lockout(Co2Lockout::default());
    store.fail_settings_reads(true);

    let service = service_on(&store);

    assert_eq!(service.settings(), Co2Settings::DEFAULT);
    let status = service.status();
    assert!(status.manual_lock);
    assert_eq!(status.ph_latch, None);
    assert_eq!(store.lockout(), Some(Co2Lockout::default()));
    service.observe_fresh(HEALTHY, Instant::now(), None);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), Instant::now()),
        closed(Co2Reason::ManualLock)
    );
}

#[tokio::test(start_paused = true)]
async fn unreadable_settings_keep_the_stored_ph_latch() {
    let store = VolatileCo2Store::default();
    let stored = Co2Lockout {
        manual_lock: false,
        ph_latch: Some(PhLatch {
            tripped_at_epoch_s: Some(1_800_000_000),
            ph: 6.2,
        }),
    };
    store.put_lockout(stored);
    store.fail_settings_reads(true);

    let status = service_on(&store).status();

    assert!(status.manual_lock);
    assert_eq!(status.ph_latch, stored.ph_latch);
    assert_eq!(store.lockout(), Some(stored));
}

#[tokio::test(start_paused = true)]
async fn a_settings_change_is_refused_while_the_record_stays_unreadable() {
    let store = VolatileCo2Store::default();
    store.put_settings(STORED_SETTINGS);
    store.fail_settings_reads(true);
    let service = service_on(&store);

    let refused = service.apply_settings(later_close());

    assert!(matches!(refused, Err(Co2SettingsError::NotPersisted(_))));
    assert_eq!(service.settings(), Co2Settings::DEFAULT);
    assert_eq!(store.settings(), Some(STORED_SETTINGS));
}

#[tokio::test(start_paused = true)]
async fn a_settings_change_after_an_unreadable_boot_is_merged_onto_the_stored_settings() {
    let store = VolatileCo2Store::default();
    store.put_settings(STORED_SETTINGS);
    store.fail_settings_reads(true);
    let service = service_on(&store);
    store.fail_settings_reads(false);

    let applied = service.apply_settings(later_close()).expect("stored");

    let expected = Co2Settings {
        close_before_sunset_min: 90,
        ..STORED_SETTINGS
    };
    assert_eq!(applied, expected);
    assert_eq!(service.settings(), expected);
    assert_eq!(store.settings(), Some(expected));
}

#[tokio::test(start_paused = true)]
async fn an_invalid_change_on_an_unreadable_record_is_reported_as_invalid() {
    let store = VolatileCo2Store::default();
    store.fail_settings_reads(true);
    let service = service_on(&store);

    let refused = service.apply_settings(Co2SettingsPatch {
        ph_floor: Some(9.0),
        ..Co2SettingsPatch::default()
    });

    assert!(matches!(refused, Err(Co2SettingsError::Invalid(_))));
}

#[tokio::test(start_paused = true)]
async fn damaged_settings_are_replaced_by_the_next_change() {
    let store = VolatileCo2Store::default();
    store.put_settings(STORED_SETTINGS);
    store.damage_settings(true);
    let service = service_on(&store);
    assert!(service.status().manual_lock);

    let applied = service.apply_settings(later_close()).expect("stored");

    let expected = Co2Settings {
        close_before_sunset_min: 90,
        ..Co2Settings::DEFAULT
    };
    assert_eq!(applied, expected);
    assert_eq!(store.settings(), Some(expected));
}

#[tokio::test(start_paused = true)]
async fn an_unreadable_store_starts_with_the_defaults_and_the_manual_lock() {
    let store = VolatileCo2Store::default();
    store.put_settings(Co2Settings {
        open_before_sunrise_min: 30,
        ..Co2Settings::DEFAULT
    });
    store.fail_reads(true);

    let service = service_on(&store);

    assert_eq!(service.settings(), Co2Settings::DEFAULT);
    assert!(service.status().manual_lock);
    service.observe_fresh(HEALTHY, Instant::now(), None);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), Instant::now()),
        closed(Co2Reason::ManualLock)
    );
}

#[tokio::test(start_paused = true)]
async fn before_the_first_record_the_status_is_closed_with_the_current_blocker() {
    let status = service_on(&VolatileCo2Store::default()).status();

    assert!(!status.open);
    assert_eq!(status.reason, Some(Co2Reason::SnapshotStale));
    assert_eq!(status.mode, Co2Mode::Auto);
    assert_eq!(status.override_expires_in_s, None);
    assert_eq!(status.window, None);
    assert_eq!(status.fault, None);
}

#[tokio::test(start_paused = true)]
async fn without_an_observation_the_conditions_count_as_stale() {
    let service = service_on(&VolatileCo2Store::default());

    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), Instant::now()),
        closed(Co2Reason::SnapshotStale)
    );
}

#[tokio::test(start_paused = true)]
async fn observed_conditions_and_the_window_drive_the_decision() {
    let service = service_on(&VolatileCo2Store::default());
    let now = Instant::now();
    service.observe_fresh(HEALTHY, now, None);

    assert_eq!(service.decide(Some(NOON_IN_JUNE), now), OPEN);
    assert_eq!(
        service.decide(Some(NIGHT_IN_JUNE), now),
        closed(Co2Reason::OutsideWindow)
    );
    assert_eq!(
        service.decide(None, now),
        closed(Co2Reason::TimeUnavailable)
    );

    service.observe_fresh(
        Co2Conditions {
            return_on: false,
            ..HEALTHY
        },
        now,
        None,
    );
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), now),
        closed(Co2Reason::ReturnOff)
    );
}

#[tokio::test(start_paused = true)]
async fn an_observation_degrades_past_its_deadlines() {
    let now = Instant::now();
    let observation = Co2Observation {
        conditions: HEALTHY,
        snapshot_valid_until: Some(at(now, 10)),
        ph_valid_until: Some(at(now, 5)),
    };
    let without_ph = Co2Conditions {
        ph: None,
        ..HEALTHY
    };
    let stale = Co2Conditions {
        ph: None,
        snapshot_fresh: false,
        ..HEALTHY
    };

    assert_eq!(observation.conditions_at(now), HEALTHY);
    assert_eq!(observation.conditions_at(at(now, 5)), without_ph);
    assert_eq!(observation.conditions_at(at(now, 10)), stale);
    assert_eq!(
        Co2Observation {
            snapshot_valid_until: None,
            ph_valid_until: None,
            ..observation
        }
        .conditions_at(now),
        stale
    );
}

#[tokio::test(start_paused = true)]
async fn the_decision_degrades_without_a_new_observation() {
    let service = service_on(&VolatileCo2Store::default());
    let now = Instant::now();
    service.observe_fresh(HEALTHY, now, None);

    assert_eq!(service.decide(Some(NOON_IN_JUNE), now), OPEN);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), at(now, 10)),
        closed(Co2Reason::SnapshotStale)
    );

    tokio::time::advance(Duration::from_secs(10)).await;
    assert_eq!(service.status().reason, Some(Co2Reason::SnapshotStale));
}

#[tokio::test(start_paused = true)]
async fn a_recorded_output_shows_up_in_the_status() {
    let service = service_on(&VolatileCo2Store::default());
    let now = Instant::now();

    assert!(service.record(true, None, None, Some(JUNE), now));
    let status = service.status();
    assert!(status.open);
    assert_eq!(status.reason, None);
    assert_eq!(status.window, Some(JUNE));

    assert!(!service.record(true, None, None, Some(JUNE), now));
    assert!(service.record(false, None, Some(Co2Fault::OutputError), Some(JUNE), now));
    assert_eq!(service.status().fault, Some(Co2Fault::OutputError));
}

#[tokio::test(start_paused = true)]
async fn an_on_override_is_refused_while_a_blocker_holds() {
    let service = service_on(&VolatileCo2Store::default());

    assert_eq!(
        service.set_override(Co2OverrideState::On, 600),
        Err(Co2OverrideError::Blocked(Co2Reason::SnapshotStale))
    );

    service.observe_fresh(
        Co2Conditions {
            leak: true,
            ..HEALTHY
        },
        Instant::now(),
        None,
    );
    assert_eq!(
        service.set_override(Co2OverrideState::On, 600),
        Err(Co2OverrideError::Blocked(Co2Reason::Leak))
    );
    assert_eq!(service.status().mode, Co2Mode::Auto);
    assert_eq!(service.next_override_expiry(), None);
}

#[tokio::test(start_paused = true)]
async fn an_on_override_opens_outside_the_window_until_it_expires() {
    let service = service_on(&VolatileCo2Store::default());
    service.observe_fresh(HEALTHY, Instant::now(), None);

    let status = service
        .set_override(Co2OverrideState::On, 600)
        .expect("no blocker holds");
    assert_eq!(status.mode, Co2Mode::ManualOn);
    assert_eq!(status.override_expires_in_s, Some(600));
    assert_eq!(service.decide(Some(NIGHT_IN_JUNE), Instant::now()), OPEN);

    tokio::time::advance(Duration::from_secs(599)).await;
    assert_eq!(service.status().override_expires_in_s, Some(1));

    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(service.status().mode, Co2Mode::Auto);
    service.observe_fresh(HEALTHY, Instant::now(), None);
    assert_eq!(
        service.decide(Some(NIGHT_IN_JUNE), Instant::now()),
        closed(Co2Reason::OutsideWindow)
    );
}

#[tokio::test(start_paused = true)]
async fn an_off_override_is_never_blocked_and_closes_inside_the_window() {
    let service = service_on(&VolatileCo2Store::default());

    let status = service
        .set_override(Co2OverrideState::Off, 60)
        .expect("off is always allowed");
    assert_eq!(status.mode, Co2Mode::ManualOff);

    service.observe_fresh(HEALTHY, Instant::now(), None);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), Instant::now()),
        closed(Co2Reason::ManualOff)
    );
}

#[tokio::test(start_paused = true)]
async fn a_blocker_during_an_on_override_closes_and_the_override_waits_it_out() {
    let service = service_on(&VolatileCo2Store::default());
    let now = Instant::now();
    service.observe_fresh(HEALTHY, now, None);
    service.set_override(Co2OverrideState::On, 600).unwrap();

    service.observe_fresh(
        Co2Conditions {
            drain_on: true,
            ..HEALTHY
        },
        now,
        None,
    );
    assert_eq!(
        service.decide(Some(NIGHT_IN_JUNE), now),
        closed(Co2Reason::WaterMoving)
    );
    assert_eq!(service.status().mode, Co2Mode::ManualOn);

    service.observe_fresh(HEALTHY, now, None);
    assert_eq!(service.decide(Some(NIGHT_IN_JUNE), now), OPEN);
}

#[tokio::test(start_paused = true)]
async fn an_override_duration_out_of_range_is_refused() {
    let service = service_on(&VolatileCo2Store::default());

    assert!(matches!(
        service.set_override(Co2OverrideState::Off, 0),
        Err(Co2OverrideError::Invalid(_))
    ));
    assert!(matches!(
        service.set_override(Co2OverrideState::Off, MAX_OVERRIDE_S + 1),
        Err(Co2OverrideError::Invalid(_))
    ));
    assert_eq!(service.status().mode, Co2Mode::Auto);
}

#[tokio::test(start_paused = true)]
async fn clearing_the_override_returns_to_auto() {
    let service = service_on(&VolatileCo2Store::default());
    service.set_override(Co2OverrideState::Off, 600).unwrap();

    service.clear_override();

    assert_eq!(service.status().mode, Co2Mode::Auto);
    assert_eq!(service.next_override_expiry(), None);
}

#[tokio::test(start_paused = true)]
async fn remaining_seconds_round_up_so_an_active_override_never_reads_zero() {
    let service = service_on(&VolatileCo2Store::default());
    service.set_override(Co2OverrideState::Off, 600).unwrap();

    tokio::time::advance(Duration::from_millis(599_500)).await;

    assert_eq!(service.status().override_expires_in_s, Some(1));
}

#[tokio::test(start_paused = true)]
async fn the_next_expiry_follows_the_live_override() {
    let service = service_on(&VolatileCo2Store::default());
    assert_eq!(service.next_override_expiry(), None);

    let start = Instant::now();
    service.set_override(Co2OverrideState::Off, 60).unwrap();
    assert_eq!(
        service.next_override_expiry(),
        Some(start + Duration::from_secs(60))
    );

    tokio::time::advance(Duration::from_secs(60)).await;
    assert_eq!(service.next_override_expiry(), None);
}

#[tokio::test(start_paused = true)]
async fn override_changes_wake_the_change_signal() {
    let service = service_on(&VolatileCo2Store::default());
    let signal = service.change_signal();

    service.set_override(Co2OverrideState::Off, 60).unwrap();
    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("set_override must notify");

    service.clear_override();
    tokio::time::timeout(Duration::from_millis(10), signal.notified())
        .await
        .expect("clear_override must notify");
}

#[tokio::test(start_paused = true)]
async fn unreadable_co2_settings_are_read_back_but_the_lock_stays() {
    let store = VolatileCo2Store::default();
    let stored = Co2Settings {
        open_before_sunrise_min: 30,
        ..Co2Settings::DEFAULT
    };
    store.put_settings(stored);
    store.fail_reads(true);
    let service = service_on(&store);
    service.observe_fresh(HEALTHY, Instant::now(), None);
    store.fail_reads(false);

    tokio::time::advance(Duration::from_secs(10)).await;
    service.observe_fresh(HEALTHY, Instant::now(), None);

    assert_eq!(service.settings(), stored);
    assert!(service.status().manual_lock);
}

#[tokio::test(start_paused = true)]
async fn the_drained_feed_closes_the_valve_live_and_releases_it_to_the_normal_rules() {
    let drained = DrainedFeed::default();
    let service = Co2Service::new(Co2Settings::DEFAULT, VolatileCo2Store::default())
        .with_drained(drained.clone());
    let now = Instant::now();
    service.observe_fresh(HEALTHY, now, None);

    assert_eq!(service.decide(Some(NOON_IN_JUNE), now), OPEN);

    drained.set(true);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), now),
        closed(Co2Reason::SystemDrained)
    );
    assert_eq!(service.status().reason, Some(Co2Reason::SystemDrained));

    drained.set(false);
    service.observe_fresh(with_ph(None), now, None);
    assert_eq!(
        service.decide(Some(NOON_IN_JUNE), now),
        closed(Co2Reason::PhUnavailable)
    );
}
