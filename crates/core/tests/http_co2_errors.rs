#![recursion_limit = "256"]

mod common;

use tokio::task::LocalSet;

use aquarium_core::adapters::outbound::memory::VolatileCo2Store;
use aquarium_core::domain::co2::{Co2Conditions, Co2Lockout, Co2Mode, Co2Settings, Co2StatusDto};

use common::{
    assert_refused, co2, co2_ok, co2_patch, co2_put, co2_settings, co2_status, co2_store_with,
    co2_with, delete_at, latched, observe_conditions, observe_ready, ready_conditions,
    start_with_co2, status_of, TestCo2, CO2_LOCK, CO2_OVERRIDE, CO2_PH_LATCH, CO2_REFUSED,
};

const MANUAL_ON: &str = r#"{"state":"on","duration_s":600}"#;

async fn assert_manual_on_blocked(co2: std::sync::Arc<TestCo2>, reason: &str) {
    let addr = start_with_co2(co2).await;

    let response = co2_put(addr, CO2_OVERRIDE, MANUAL_ON).await;

    assert_refused(&response, 409, reason);
    assert_eq!(co2_status(addr).await.mode, Co2Mode::Auto);
}

#[tokio::test]
async fn an_out_of_range_patch_is_a_bad_request() {
    LocalSet::new()
        .run_until(async {
            let store = VolatileCo2Store::default();
            let addr = start_with_co2(co2_with(store.clone())).await;

            for payload in [
                r#"{"ph_floor":5.0}"#,
                r#"{"ph_trip_s":5}"#,
                r#"{"open_before_sunrise_min":181}"#,
            ] {
                let response = co2_patch(addr, payload).await;
                assert_eq!(status_of(&response), 400, "{payload} got: {response}");
            }

            assert_eq!(co2_settings(addr).await, Co2Settings::DEFAULT);
            assert_eq!(store.settings(), None);
        })
        .await;
}

#[tokio::test]
async fn an_unusable_override_is_a_bad_request() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2();
            observe_ready(&co2, 6.8);
            let addr = start_with_co2(co2).await;

            for payload in [
                r#"{"state":"off","duration_s":0}"#,
                r#"{"state":"off","duration_s":14401}"#,
                r#"{"state":"off"}"#,
                r#"{"state":"open","duration_s":60}"#,
                r#"{"state":"on","duration_s":-1}"#,
                r#"{"state":"on","duration_s":1.5}"#,
                r#"{"state":"on","duration_s":60"#,
            ] {
                let response = co2_put(addr, CO2_OVERRIDE, payload).await;
                assert_eq!(status_of(&response), 400, "{payload} got: {response}");
                assert_eq!(co2_status(addr).await.mode, Co2Mode::Auto, "{payload}");
            }
        })
        .await;
}

#[tokio::test]
async fn an_unusable_lock_is_a_bad_request() {
    LocalSet::new()
        .run_until(async {
            let store = VolatileCo2Store::default();
            let addr = start_with_co2(co2_with(store.clone())).await;

            let response = co2_put(addr, CO2_LOCK, r#"{"locked":"yes"}"#).await;

            assert_eq!(status_of(&response), 400, "got: {response}");
            let status = co2_status(addr).await;
            assert_eq!(status.mode, Co2Mode::Auto);
            assert!(!status.manual_lock);
            assert_eq!(store.lockout(), None);
        })
        .await;
}

#[tokio::test]
async fn a_manual_on_without_a_fresh_snapshot_is_a_conflict() {
    LocalSet::new()
        .run_until(assert_manual_on_blocked(co2(), "snapshot_stale"))
        .await;
}

#[tokio::test]
async fn a_manual_on_without_pump_supervision_is_a_conflict() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2();
            observe_conditions(
                &co2,
                Co2Conditions {
                    pumps_supervised: false,
                    ..ready_conditions(6.8)
                },
            );

            assert_manual_on_blocked(co2, "pumps_unsupervised").await;
        })
        .await;
}

#[tokio::test]
async fn a_manual_on_without_a_flood_probe_reading_is_a_conflict() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2();
            observe_conditions(
                &co2,
                Co2Conditions {
                    flood_known: false,
                    ..ready_conditions(6.8)
                },
            );

            assert_manual_on_blocked(co2, "flood_unavailable").await;
        })
        .await;
}

#[tokio::test]
async fn a_manual_on_under_the_manual_lock_is_a_conflict() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2();
            observe_ready(&co2, 6.8);
            let addr = start_with_co2(co2).await;
            let locked: Co2StatusDto = co2_ok(&co2_put(addr, CO2_LOCK, r#"{"locked":true}"#).await);
            assert!(locked.manual_lock);

            let response = co2_put(addr, CO2_OVERRIDE, r#"{"state":"on","duration_s":60}"#).await;

            assert_refused(&response, 409, "manual_lock");
            assert_eq!(co2_status(addr).await.mode, Co2Mode::Auto);
        })
        .await;
}

#[tokio::test]
async fn a_manual_on_under_the_ph_latch_is_a_conflict() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2_with(co2_store_with(latched()));
            observe_ready(&co2, 6.8);
            let addr = start_with_co2(co2).await;

            let response = co2_put(addr, CO2_OVERRIDE, r#"{"state":"on","duration_s":60}"#).await;

            assert_refused(&response, 409, "ph_low");
            assert_eq!(co2_status(addr).await.mode, Co2Mode::Auto);
        })
        .await;
}

#[tokio::test]
async fn a_latch_is_kept_without_a_ph_reading() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2_with(co2_store_with(latched()))).await;

            let response = delete_at(addr, CO2_PH_LATCH).await;

            assert_refused(&response, 409, "ph_unavailable");
            assert_eq!(co2_status(addr).await.ph_latch, latched().ph_latch);
        })
        .await;
}

#[tokio::test]
async fn a_latch_is_kept_while_the_ph_is_below_the_floor() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2_with(co2_store_with(latched()));
            observe_ready(&co2, 6.2);
            let addr = start_with_co2(co2).await;

            let response = delete_at(addr, CO2_PH_LATCH).await;

            assert_refused(&response, 409, "ph_low");
            assert_eq!(co2_status(addr).await.ph_latch, latched().ph_latch);
        })
        .await;
}

#[tokio::test]
async fn a_patch_that_cannot_be_stored_is_a_server_error() {
    LocalSet::new()
        .run_until(async {
            let store = VolatileCo2Store::default();
            let addr = start_with_co2(co2_with(store.clone())).await;
            store.fail_writes(true);

            let response = co2_patch(addr, r#"{"ph_floor":6.6}"#).await;

            assert_refused(&response, 500, CO2_REFUSED);
            assert_eq!(co2_settings(addr).await, Co2Settings::DEFAULT);
            assert_eq!(store.settings(), None);
        })
        .await;
}

#[tokio::test]
async fn a_lock_that_cannot_be_stored_is_a_server_error_but_holds() {
    LocalSet::new()
        .run_until(async {
            let store = VolatileCo2Store::default();
            let addr = start_with_co2(co2_with(store.clone())).await;
            store.fail_writes(true);

            let response = co2_put(addr, CO2_LOCK, r#"{"locked":true}"#).await;

            assert_refused(&response, 500, CO2_REFUSED);
            assert!(co2_status(addr).await.manual_lock);
            assert_eq!(store.lockout(), None);
        })
        .await;
}

#[tokio::test]
async fn an_unlock_that_cannot_be_stored_is_a_server_error() {
    LocalSet::new()
        .run_until(async {
            let store = co2_store_with(Co2Lockout::SAFE);
            let addr = start_with_co2(co2_with(store.clone())).await;
            store.fail_writes(true);

            let response = co2_put(addr, CO2_LOCK, r#"{"locked":false}"#).await;

            assert_refused(&response, 500, CO2_REFUSED);
            assert!(co2_status(addr).await.manual_lock);
            assert_eq!(store.lockout(), Some(Co2Lockout::SAFE));
        })
        .await;
}

#[tokio::test]
async fn a_latch_clear_that_cannot_be_stored_is_a_server_error() {
    LocalSet::new()
        .run_until(async {
            let store = co2_store_with(latched());
            let co2 = co2_with(store.clone());
            observe_ready(&co2, 6.8);
            let addr = start_with_co2(co2).await;
            store.fail_writes(true);

            let response = delete_at(addr, CO2_PH_LATCH).await;

            assert_refused(&response, 500, CO2_REFUSED);
            assert_eq!(co2_status(addr).await.ph_latch, latched().ph_latch);
            assert_eq!(store.lockout(), Some(latched()));
        })
        .await;
}
