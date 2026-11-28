#![recursion_limit = "256"]

mod common;

use tokio::task::LocalSet;

use aquarium_core::domain::co2::{Co2Conditions, Co2Lockout, Co2Mode, Co2Settings, Co2StatusDto};

use common::{
    assert_refused, body, co2, co2_with, delete_at, get, latched, observe_conditions,
    observe_ready, parse_body, raw, ready_conditions, start_with_co2, status_of, Co2Store,
    CO2_REFUSED, TOKEN,
};

const STATUS: &str = "/api/co2";
const SETTINGS: &str = "/api/co2/settings";
const OVERRIDE: &str = "/api/co2/override";
const LOCK: &str = "/api/co2/lock";
const PH_LATCH: &str = "/api/co2/ph-latch";

fn ok<T: serde::de::DeserializeOwned>(response: &str) -> T {
    assert_eq!(status_of(response), 200, "got: {response}");
    parse_body(response)
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-4,
        "expected ~{expected}, got {actual}"
    );
}

async fn put(addr: std::net::SocketAddr, path: &str, json: &str) -> String {
    raw(addr, &body("PUT", path, Some(TOKEN), json)).await
}

async fn patch(addr: std::net::SocketAddr, json: &str) -> String {
    raw(addr, &body("PATCH", SETTINGS, Some(TOKEN), json)).await
}

#[tokio::test]
async fn co2_routes_require_the_token() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            for request in [
                get(STATUS, None),
                get(SETTINGS, None),
                body("PATCH", SETTINGS, None, r#"{"ph_floor":6.5}"#),
                body("PUT", OVERRIDE, None, r#"{"state":"off","duration_s":60}"#),
                body("DELETE", OVERRIDE, None, ""),
                body("PUT", LOCK, None, r#"{"locked":true}"#),
                body("DELETE", PH_LATCH, None, ""),
            ] {
                let response = raw(addr, &request).await;
                assert_eq!(status_of(&response), 401, "got: {response}");
            }
        })
        .await;
}

#[tokio::test]
async fn the_status_starts_in_auto_without_a_lockout() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let status: Co2StatusDto = ok(&raw(addr, &get(STATUS, Some(TOKEN))).await);

            assert!(!status.open);
            assert_eq!(status.mode, Co2Mode::Auto);
            assert_eq!(status.override_expires_in_s, None);
            assert!(!status.manual_lock);
            assert_eq!(status.ph_latch, None);
        })
        .await;
}

#[tokio::test]
async fn the_status_shows_the_stored_lockout() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2_with(Co2Store::with_lockout(Co2Lockout {
                manual_lock: true,
                ..latched()
            })))
            .await;

            let status: Co2StatusDto = ok(&raw(addr, &get(STATUS, Some(TOKEN))).await);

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
            let addr = start_with_co2(co2()).await;

            let served: Co2Settings = ok(&raw(addr, &get(SETTINGS, Some(TOKEN))).await);
            assert_eq!(served.open_before_sunrise_min, 60);
            assert_close(served.ph_floor, 6.4);

            let patched: Co2Settings =
                ok(&patch(addr, r#"{"ph_floor":6.6,"open_before_sunrise_min":90}"#).await);
            assert_close(patched.ph_floor, 6.6);
            assert_eq!(patched.open_before_sunrise_min, 90);
            assert_eq!(patched.ph_trip_s, Co2Settings::DEFAULT.ph_trip_s);

            let read: Co2Settings = ok(&raw(addr, &get(SETTINGS, Some(TOKEN))).await);
            assert_close(read.ph_floor, 6.6);
        })
        .await;
}

#[tokio::test]
async fn an_out_of_range_patch_is_a_bad_request() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            for payload in [
                r#"{"ph_floor":5.0}"#,
                r#"{"ph_trip_s":5}"#,
                r#"{"open_before_sunrise_min":181}"#,
            ] {
                let response = patch(addr, payload).await;
                assert_eq!(status_of(&response), 400, "{payload} got: {response}");
            }

            let read: Co2Settings = ok(&raw(addr, &get(SETTINGS, Some(TOKEN))).await);
            assert_eq!(read, Co2Settings::DEFAULT);
        })
        .await;
}

#[tokio::test]
async fn a_patch_that_cannot_be_stored_is_a_server_error() {
    LocalSet::new()
        .run_until(async {
            let store = Co2Store::default();
            let addr = start_with_co2(co2_with(store.clone())).await;
            store.fail_writes(true);

            let response = patch(addr, r#"{"ph_floor":6.6}"#).await;

            assert_refused(&response, 500, CO2_REFUSED);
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
                ok(&put(addr, OVERRIDE, r#"{"state":"on","duration_s":600}"#).await);

            assert_eq!(status.mode, Co2Mode::ManualOn);
            let expires = status.override_expires_in_s.expect("an expiry");
            assert!((599..=600).contains(&expires), "got {expires}");
        })
        .await;
}

#[tokio::test]
async fn a_manual_on_without_a_fresh_snapshot_is_a_conflict() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let response = put(addr, OVERRIDE, r#"{"state":"on","duration_s":600}"#).await;

            assert_refused(&response, 409, "snapshot_stale");
            let status: Co2StatusDto = ok(&raw(addr, &get(STATUS, Some(TOKEN))).await);
            assert_eq!(status.mode, Co2Mode::Auto);
        })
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
            let addr = start_with_co2(co2).await;

            let response = put(addr, OVERRIDE, r#"{"state":"on","duration_s":600}"#).await;

            assert_refused(&response, 409, "pumps_unsupervised");
            let status: Co2StatusDto = ok(&raw(addr, &get(STATUS, Some(TOKEN))).await);
            assert_eq!(status.mode, Co2Mode::Auto);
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
            let addr = start_with_co2(co2).await;

            let response = put(addr, OVERRIDE, r#"{"state":"on","duration_s":600}"#).await;

            assert_refused(&response, 409, "flood_unavailable");
            let status: Co2StatusDto = ok(&raw(addr, &get(STATUS, Some(TOKEN))).await);
            assert_eq!(status.mode, Co2Mode::Auto);
        })
        .await;
}

#[tokio::test]
async fn a_manual_off_is_accepted_while_blocked() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let status: Co2StatusDto =
                ok(&put(addr, OVERRIDE, r#"{"state":"off","duration_s":60}"#).await);

            assert_eq!(status.mode, Co2Mode::ManualOff);
        })
        .await;
}

#[tokio::test]
async fn an_override_outside_the_duration_bounds_is_a_bad_request() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            for payload in [
                r#"{"state":"off","duration_s":0}"#,
                r#"{"state":"off","duration_s":14401}"#,
                r#"{"state":"off"}"#,
            ] {
                let response = put(addr, OVERRIDE, payload).await;
                assert_eq!(status_of(&response), 400, "{payload} got: {response}");
            }
        })
        .await;
}

#[tokio::test]
async fn deleting_the_override_returns_to_auto() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;
            put(addr, OVERRIDE, r#"{"state":"off","duration_s":600}"#).await;

            let response = delete_at(addr, OVERRIDE).await;
            assert_eq!(status_of(&response), 204, "got: {response}");

            let status: Co2StatusDto = ok(&raw(addr, &get(STATUS, Some(TOKEN))).await);
            assert_eq!(status.mode, Co2Mode::Auto);
        })
        .await;
}

#[tokio::test]
async fn the_manual_lock_is_set_and_released() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let locked: Co2StatusDto = ok(&put(addr, LOCK, r#"{"locked":true}"#).await);
            assert!(locked.manual_lock);

            let released: Co2StatusDto = ok(&put(addr, LOCK, r#"{"locked":false}"#).await);
            assert!(!released.manual_lock);
        })
        .await;
}

#[tokio::test]
async fn a_lock_that_cannot_be_stored_is_a_server_error() {
    LocalSet::new()
        .run_until(async {
            let store = Co2Store::default();
            let addr = start_with_co2(co2_with(store.clone())).await;
            store.fail_writes(true);

            let response = put(addr, LOCK, r#"{"locked":true}"#).await;

            assert_refused(&response, 500, CO2_REFUSED);
        })
        .await;
}

#[tokio::test]
async fn clearing_a_missing_latch_returns_the_status() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2()).await;

            let status: Co2StatusDto = ok(&delete_at(addr, PH_LATCH).await);

            assert_eq!(status.ph_latch, None);
        })
        .await;
}

#[tokio::test]
async fn a_latch_is_kept_without_a_ph_reading() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_co2(co2_with(Co2Store::with_lockout(latched()))).await;

            let response = delete_at(addr, PH_LATCH).await;

            assert_refused(&response, 409, "ph_unavailable");
        })
        .await;
}

#[tokio::test]
async fn a_latch_is_kept_while_the_ph_is_below_the_floor() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2_with(Co2Store::with_lockout(latched()));
            observe_ready(&co2, 6.2);
            let addr = start_with_co2(co2).await;

            let response = delete_at(addr, PH_LATCH).await;

            assert_refused(&response, 409, "ph_low");
        })
        .await;
}

#[tokio::test]
async fn a_latch_is_cleared_once_the_ph_recovers() {
    LocalSet::new()
        .run_until(async {
            let co2 = co2_with(Co2Store::with_lockout(latched()));
            observe_ready(&co2, 6.8);
            let addr = start_with_co2(co2).await;

            let status: Co2StatusDto = ok(&delete_at(addr, PH_LATCH).await);

            assert_eq!(status.ph_latch, None);
        })
        .await;
}

#[tokio::test]
async fn a_latch_clear_that_cannot_be_stored_is_a_server_error() {
    LocalSet::new()
        .run_until(async {
            let store = Co2Store::with_lockout(latched());
            let co2 = co2_with(store.clone());
            observe_ready(&co2, 6.8);
            let addr = start_with_co2(co2).await;
            store.fail_writes(true);

            let response = delete_at(addr, PH_LATCH).await;

            assert_refused(&response, 500, CO2_REFUSED);
        })
        .await;
}
