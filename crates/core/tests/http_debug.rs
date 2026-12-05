#![recursion_limit = "256"]

mod common;

use std::sync::Arc;

use serde_json::Value;
use tokio::task::LocalSet;

use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;
use aquarium_core::domain::debug::{DebugConditions, DebugOutput};
use aquarium_core::domain::pump::PumpId;

use common::{
    body, debug_put, debug_service, get, parse_body, raw, safe_debug_conditions, start,
    start_debug, status_of, DebugBench, TOKEN,
};

fn payload(response: &str) -> &str {
    response.split_once("\r\n\r\n").expect("headers end").1
}

fn find<'a>(state: &'a Value, group: &str, id: &str) -> &'a Value {
    state["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|output| output["group"] == group && output["id"] == id)
        .expect("output listed")
}

#[tokio::test]
async fn get_lists_every_output_with_interlocks_on() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = raw(addr, &get("/api/debug", Some(TOKEN))).await;

            assert_eq!(status_of(&response), 200, "got: {response}");
            let state: Value = parse_body(&response);
            assert_eq!(state["interlocks"]["enabled"], true);
            assert_eq!(state["outputs"].as_array().unwrap().len(), 16);
            assert_eq!(state["outputs"][14]["group"], "sump_light");
            assert_eq!(state["outputs"][15]["group"], "co2");
            assert_eq!(state["outputs"][15]["id"], "valve");
        })
        .await;
}

#[tokio::test]
async fn a_pump_switches_on_with_the_default_limit() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = debug_put(addr, "/api/debug/pumps/return", r#"{"on":true}"#).await;

            assert_eq!(status_of(&response), 200, "got: {response}");
            let state: Value = parse_body(&response);
            let pump = find(&state, "pumps", "return");
            assert_eq!(pump["on"], true);
            assert_eq!(pump["remaining_s"].as_u64(), Some(600));
        })
        .await;
}

#[tokio::test]
async fn rgbw_takes_a_duty() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = debug_put(
                addr,
                "/api/debug/rgbw/blue",
                r#"{"duty_percent":35,"duration_s":60}"#,
            )
            .await;

            assert_eq!(status_of(&response), 200, "got: {response}");
            let state: Value = parse_body(&response);
            let blue = find(&state, "rgbw", "blue");
            assert_eq!(blue["duty_percent"].as_u64(), Some(35));
            assert_eq!(blue["remaining_s"].as_u64(), Some(60));
        })
        .await;
}

#[tokio::test]
async fn the_sump_light_switches_on() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = debug_put(addr, "/api/debug/sump-light", r#"{"on":true}"#).await;

            assert_eq!(status_of(&response), 200, "got: {response}");
            let state: Value = parse_body(&response);
            assert_eq!(find(&state, "sump_light", "light")["on"], true);
        })
        .await;
}

#[tokio::test]
async fn the_co2_valve_opens_once_the_return_pump_runs() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;

            let blocked = debug_put(addr, "/api/debug/co2", r#"{"on":true}"#).await;
            assert_eq!(status_of(&blocked), 409, "got: {blocked}");
            assert_eq!(payload(&blocked), "return_off");

            let pump = debug_put(addr, "/api/debug/pumps/return", r#"{"on":true}"#).await;
            assert_eq!(status_of(&pump), 200, "got: {pump}");

            let response = debug_put(addr, "/api/debug/co2", r#"{"on":true}"#).await;
            assert_eq!(status_of(&response), 200, "got: {response}");
            let state: Value = parse_body(&response);
            let valve = find(&state, "co2", "valve");
            assert_eq!(valve["on"], true);
            assert_eq!(valve["remaining_s"].as_u64(), Some(600));
        })
        .await;
}

#[tokio::test]
async fn co2_below_the_ph_floor_is_a_conflict() {
    LocalSet::new()
        .run_until(async {
            let service = debug_service(DebugBench::default());
            service.observe(DebugConditions {
                ph: Some(6.0),
                ..safe_debug_conditions()
            });
            let addr = start_debug(service).await;

            let pump = debug_put(addr, "/api/debug/pumps/return", r#"{"on":true}"#).await;
            assert_eq!(status_of(&pump), 200, "got: {pump}");

            let response = debug_put(addr, "/api/debug/co2", r#"{"on":true}"#).await;
            assert_eq!(status_of(&response), 409, "got: {response}");
            assert_eq!(payload(&response), "ph_low");
        })
        .await;
}

#[tokio::test]
async fn a_duration_over_the_limit_is_a_bad_request() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = debug_put(
                addr,
                "/api/debug/heaters/tank",
                r#"{"on":true,"duration_s":121}"#,
            )
            .await;

            assert_eq!(status_of(&response), 400, "got: {response}");
            assert_eq!(
                payload(&response),
                "duration_s exceeds the debug limit for this output"
            );
        })
        .await;
}

#[tokio::test]
async fn a_zero_duration_is_a_bad_request() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = debug_put(
                addr,
                "/api/debug/pumps/return",
                r#"{"on":true,"duration_s":0}"#,
            )
            .await;

            assert_eq!(status_of(&response), 400, "got: {response}");
            assert_eq!(payload(&response), "duration_s must be at least 1");
        })
        .await;
}

#[tokio::test]
async fn a_duty_over_one_hundred_is_a_bad_request() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = debug_put(addr, "/api/debug/rgbw/red", r#"{"duty_percent":101}"#).await;

            assert_eq!(status_of(&response), 400, "got: {response}");
            assert_eq!(payload(&response), "duty_percent must be between 0 and 100");
        })
        .await;
}

#[tokio::test]
async fn an_unknown_output_is_not_found() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = debug_put(addr, "/api/debug/pumps/skimmer", r#"{"on":true}"#).await;

            assert_eq!(status_of(&response), 404, "got: {response}");
        })
        .await;
}

#[tokio::test]
async fn a_blocked_output_is_a_conflict_naming_the_blocker() {
    LocalSet::new()
        .run_until(async {
            let service = debug_service(DebugBench::default());
            service.observe(DebugConditions {
                levels: None,
                ..safe_debug_conditions()
            });
            let addr = start_debug(service).await;
            let response = debug_put(addr, "/api/debug/reservoir/mixer", r#"{"on":true}"#).await;

            assert_eq!(status_of(&response), 409, "got: {response}");
            assert_eq!(payload(&response), "levels_unavailable");
        })
        .await;
}

#[tokio::test]
async fn a_hardware_error_is_a_server_error() {
    LocalSet::new()
        .run_until(async {
            let bench = DebugBench::default();
            *bench.failing.lock().unwrap() = Some(DebugOutput::Pump(PumpId::Drain));
            let addr = start_debug(debug_service(bench)).await;
            let response = debug_put(addr, "/api/debug/pumps/drain", r#"{"on":true}"#).await;

            assert_eq!(status_of(&response), 500, "got: {response}");
            assert_eq!(payload(&response), "relay refused");
        })
        .await;
}

#[tokio::test]
async fn interlocks_can_be_switched_off_and_all_off_clears_everything() {
    LocalSet::new()
        .run_until(async {
            let service = debug_service(DebugBench::default());
            service.observe(DebugConditions {
                levels: None,
                ..safe_debug_conditions()
            });
            let addr = start_debug(Arc::clone(&service)).await;

            let response = debug_put(addr, "/api/debug/interlocks", r#"{"enabled":false}"#).await;
            assert_eq!(status_of(&response), 200, "got: {response}");
            let state: Value = parse_body(&response);
            assert_eq!(state["interlocks"]["enabled"], false);

            let response = debug_put(addr, "/api/debug/reservoir/mixer", r#"{"on":true}"#).await;
            assert_eq!(status_of(&response), 200, "got: {response}");

            let response = raw(addr, &body("POST", "/api/debug/all-off", Some(TOKEN), "")).await;
            assert_eq!(status_of(&response), 200, "got: {response}");
            let state: Value = parse_body(&response);
            assert!(state["outputs"]
                .as_array()
                .unwrap()
                .iter()
                .all(|output| output["on"] == false));
        })
        .await;
}

#[tokio::test]
async fn the_debug_api_needs_the_token() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;
            let response = raw(addr, &get("/api/debug", None)).await;

            assert_eq!(status_of(&response), 401, "got: {response}");
        })
        .await;
}

#[tokio::test]
async fn the_debug_router_serves_read_routes() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;

            for path in [
                "/api/telemetry",
                "/api/health",
                "/api/probe",
                "/api/calibration",
            ] {
                let response = raw(addr, &get(path, Some(TOKEN))).await;
                assert_ne!(status_of(&response), 404, "{path} got: {response}");
            }

            let calibration: Value =
                parse_body(&raw(addr, &get("/api/calibration", Some(TOKEN))).await);
            assert!(calibration["ph"].is_object(), "{calibration}");
        })
        .await;
}

#[tokio::test]
async fn the_debug_router_serves_no_control_routes() {
    LocalSet::new()
        .run_until(async {
            let addr = start_debug(debug_service(DebugBench::default())).await;

            for path in [
                "/api/pumps",
                "/api/heaters",
                "/api/reservoir",
                "/api/sump-light",
                "/api/lighting/override",
                "/api/co2",
                "/api/co2/settings",
            ] {
                let response = raw(addr, &get(path, Some(TOKEN))).await;
                assert_eq!(status_of(&response), 404, "{path} got: {response}");
            }

            let lock = debug_put(addr, "/api/co2/lock", r#"{"locked":false}"#).await;
            assert_eq!(status_of(&lock), 404, "got: {lock}");

            let calibration =
                raw(addr, &body("PATCH", "/api/calibration", Some(TOKEN), "{}")).await;
            assert_eq!(status_of(&calibration), 405, "got: {calibration}");
        })
        .await;
}

#[tokio::test]
async fn the_normal_router_has_no_debug_api() {
    LocalSet::new()
        .run_until(async {
            let addr = start(Arc::new(InMemoryTelemetryStore::new())).await;
            let response = raw(addr, &get("/api/debug", Some(TOKEN))).await;
            assert_eq!(status_of(&response), 404, "got: {response}");

            let co2 = raw(addr, &get("/api/co2", Some(TOKEN))).await;
            assert_ne!(status_of(&co2), 404, "got: {co2}");
        })
        .await;
}
