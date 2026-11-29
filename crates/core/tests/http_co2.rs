#![recursion_limit = "256"]

mod common;

use serde_json::{json, Value};
use tokio::task::LocalSet;

use aquarium_core::adapters::outbound::memory::VolatileCo2Store;
use aquarium_core::domain::co2::{Co2Lockout, Co2Mode, Co2Settings, Co2StatusDto};

use common::{
    body, co2, co2_ok, co2_patch, co2_put, co2_settings, co2_status, co2_store_with, co2_with,
    delete_at, get, latched, observe_ready, raw, start_with_co2, status_of, CO2_LOCK, CO2_OVERRIDE,
    CO2_PH_LATCH, CO2_SETTINGS, CO2_STATUS, TOKEN,
};

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "expected ~{expected}, got {actual}"
    );
}

#[tokio::test]
async fn co2_routes_require_the_token() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            for request in [
                get(CO2_STATUS, None),
                get(CO2_SETTINGS, None),
                body("PATCH", CO2_SETTINGS, None, r#"{"ph_floor":6.5}"#),
                body(
                    "PUT",
                    CO2_OVERRIDE,
                    None,
                    r#"{"state":"off","duration_s":60}"#,
                ),
                body("DELETE", CO2_OVERRIDE, None, ""),
                body("PUT", CO2_LOCK, None, r#"{"locked":true}"#),
                body("DELETE", CO2_PH_LATCH, None, ""),
            ] {
                let response = raw(addr, &request).await;
                assert_eq!(status_of(&response), 401, "got: {response}");
            }
        })
        .await;
}

#[tokio::test]
async fn the_status_starts_closed_in_auto_without_a_lockout() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let status: Value = co2_ok(&raw(addr, &get(CO2_STATUS, Some(TOKEN))).await);

            assert_eq!(
                status,
                json!({
                    "open": false,
                    "reason": "snapshot_stale",
                    "mode": "auto",
                    "override_expires_in_s": null,
                    "manual_lock": false,
                    "ph_latch": null,
                    "lockout_unsaved": false,
                    "window": null,
                    "fault": null,
                })
            );
        })
        .await;
}

#[tokio::test]
async fn the_status_shows_the_stored_lockout() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2_with(co2_store_with(Co2Lockout {
                manual_lock: true,
                ..latched()
            })))
            .await;

            let status = co2_status(addr).await;

            assert!(status.manual_lock);
            let latch = status.ph_latch.expect("the stored latch");
            assert_eq!(latch.tripped_at_epoch_s, Some(1_750_000_000));
            assert_close(latch.ph, 6.2);
        })
        .await;
}

#[tokio::test]
async fn settings_are_served_and_patched() {
    LocalSet::new()
        .run_until(async {
            let store = VolatileCo2Store::default();
            let addr = start_with_co2(co2_with(store.clone())).await;

            let served = co2_settings(addr).await;
            assert_eq!(served.open_before_sunrise_min, 60);
            assert_close(served.ph_floor, 6.4);

            let patched: Co2Settings =
                co2_ok(&co2_patch(addr, r#"{"ph_floor":6.6,"open_before_sunrise_min":90}"#).await);
            assert_close(patched.ph_floor, 6.6);
            assert_eq!(patched.open_before_sunrise_min, 90);
            assert_eq!(patched.ph_trip_s, Co2Settings::DEFAULT.ph_trip_s);

            assert_eq!(co2_settings(addr).await, patched);
            assert_eq!(store.settings(), Some(patched));
        })
        .await;
}

#[tokio::test]
async fn a_manual_on_is_accepted_when_nothing_blocks_it() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2();
            observe_ready(&co2, 6.8);
            let addr = start_with_co2(co2).await;

            let status: Co2StatusDto =
                co2_ok(&co2_put(addr, CO2_OVERRIDE, r#"{"state":"on","duration_s":600}"#).await);

            assert_eq!(status.mode, Co2Mode::ManualOn);
            let expires = status.override_expires_in_s.expect("an expiry");
            assert!((599..=600).contains(&expires), "got {expires}");
        })
        .await;
}

#[tokio::test]
async fn a_manual_off_is_accepted_while_blocked() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let status: Co2StatusDto =
                co2_ok(&co2_put(addr, CO2_OVERRIDE, r#"{"state":"off","duration_s":60}"#).await);

            assert_eq!(status.mode, Co2Mode::ManualOff);
        })
        .await;
}

#[tokio::test]
async fn an_override_at_the_duration_limit_is_accepted() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let status: Co2StatusDto =
                co2_ok(&co2_put(addr, CO2_OVERRIDE, r#"{"state":"off","duration_s":14400}"#).await);

            assert_eq!(status.mode, Co2Mode::ManualOff);
            let expires = status.override_expires_in_s.expect("an expiry");
            assert!((14_399..=14_400).contains(&expires), "got {expires}");
        })
        .await;
}

#[tokio::test]
async fn deleting_the_override_returns_to_auto() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;
            co2_put(addr, CO2_OVERRIDE, r#"{"state":"off","duration_s":600}"#).await;

            let response = delete_at(addr, CO2_OVERRIDE).await;
            assert_eq!(status_of(&response), 204, "got: {response}");

            assert_eq!(co2_status(addr).await.mode, Co2Mode::Auto);
        })
        .await;
}

#[tokio::test]
async fn the_manual_lock_is_set_and_released() {
    LocalSet::new()
        .run_until(async {
            let store = VolatileCo2Store::default();
            let addr = start_with_co2(co2_with(store.clone())).await;

            let locked: Co2StatusDto = co2_ok(&co2_put(addr, CO2_LOCK, r#"{"locked":true}"#).await);
            assert!(locked.manual_lock);
            assert_eq!(store.lockout(), Some(Co2Lockout::SAFE));

            let released: Co2StatusDto =
                co2_ok(&co2_put(addr, CO2_LOCK, r#"{"locked":false}"#).await);
            assert!(!released.manual_lock);
            assert_eq!(store.lockout(), Some(Co2Lockout::default()));
        })
        .await;
}

#[tokio::test]
async fn the_manual_lock_keeps_the_stored_latch() {
    LocalSet::new()
        .run_until(async {
            let store = co2_store_with(latched());
            let addr = start_with_co2(co2_with(store.clone())).await;

            let locked: Co2StatusDto = co2_ok(&co2_put(addr, CO2_LOCK, r#"{"locked":true}"#).await);

            assert!(locked.manual_lock);
            assert_eq!(
                store.lockout(),
                Some(Co2Lockout {
                    manual_lock: true,
                    ..latched()
                })
            );
        })
        .await;
}

#[tokio::test]
async fn clearing_a_missing_latch_returns_the_status() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let status: Co2StatusDto = co2_ok(&delete_at(addr, CO2_PH_LATCH).await);

            assert_eq!(status.ph_latch, None);
        })
        .await;
}

#[tokio::test]
async fn a_latch_is_cleared_once_the_ph_recovers() {
    LocalSet::new()
        .run_until(async {
            let store = co2_store_with(latched());
            let co2 = co2_with(store.clone());
            observe_ready(&co2, 6.8);
            let addr = start_with_co2(co2).await;

            let status: Co2StatusDto = co2_ok(&delete_at(addr, CO2_PH_LATCH).await);

            assert_eq!(status.ph_latch, None);
            assert_eq!(store.lockout(), Some(Co2Lockout::default()));
        })
        .await;
}
