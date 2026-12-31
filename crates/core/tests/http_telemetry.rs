#![recursion_limit = "256"]

mod common;

use std::sync::Arc;

use tokio::task::LocalSet;

use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;
use aquarium_core::domain::metrics::{TankTelemetryDto, WaterLevelMetricsDto};
use aquarium_core::domain::storage::{RecordFault, StorageRecordDto};
use aquarium_core::domain::water::{WaterLevelRole, WaterLevelSnapshot, WaterLevelState};
use aquarium_core::ports::outbound::TelemetrySink;

use common::{get, raw, start, TOKEN};

#[tokio::test]
async fn telemetry_with_a_valid_token_returns_the_snapshot() {
    LocalSet::new()
        .run_until(async {
            let store = Arc::new(InMemoryTelemetryStore::new());
            let mut snapshot = TankTelemetryDto::empty();
            snapshot.temperature.tank_celsius = Some(26.5);
            snapshot.system_health.uptime_seconds = 99;
            store.publish(snapshot);

            let addr = start(Arc::clone(&store)).await;
            let response = raw(addr, &get("/api/telemetry", Some(TOKEN))).await;

            assert!(response.starts_with("HTTP/1.1 200"), "got: {response}");
            let snapshot: serde_json::Value =
                serde_json::from_str(common::response_body(&response))
                    .expect("decrypted body is json");
            assert_eq!(snapshot["system_health"]["uptime_seconds"], 99);
            let tank = snapshot["temperature"]["tank_celsius"]
                .as_f64()
                .expect("a tank reading in the body");
            assert!((tank - 26.5).abs() < 1e-3, "got: {tank}");
        })
        .await;
}

#[tokio::test]
async fn health_with_a_valid_token_returns_system_health() {
    LocalSet::new()
        .run_until(async {
            let store = Arc::new(InMemoryTelemetryStore::new());
            let mut snapshot = TankTelemetryDto::empty();
            snapshot.system_health.storage_records = vec![StorageRecordDto {
                record: "cal_rec".into(),
                state: RecordFault::Damaged,
            }];
            store.publish(snapshot);
            let addr = start(store).await;
            let response = raw(addr, &get("/api/health", Some(TOKEN))).await;

            assert!(response.starts_with("HTTP/1.1 200"), "got: {response}");
            assert!(response.contains("free_heap_kb"), "got: {response}");
            assert!(response.contains("min_free_stack_kb"), "got: {response}");
            let (_, body) = response.split_once("\r\n\r\n").unwrap();
            let health: serde_json::Value = serde_json::from_str(body).unwrap();
            assert_eq!(
                health["storage_records"],
                serde_json::json!([
                    { "record": "cal_rec", "state": "damaged" }
                ])
            );
        })
        .await;
}

#[tokio::test]
async fn telemetry_exposes_the_water_level_section() {
    LocalSet::new()
        .run_until(async {
            let store = Arc::new(InMemoryTelemetryStore::new());

            let mut snapshot = TankTelemetryDto::empty();
            let mut levels = WaterLevelSnapshot::dry();
            levels.sensors[WaterLevelRole::SumpPump.index()].state = WaterLevelState::Wet;
            levels.sensors[WaterLevelRole::MainTank.index()].faulty = true;
            snapshot.water_level = WaterLevelMetricsDto::from(&levels);
            store.publish(snapshot);

            let addr = start(Arc::clone(&store)).await;
            let response = raw(addr, &get("/api/telemetry", Some(TOKEN))).await;

            assert!(response.starts_with("HTTP/1.1 200"), "got: {response}");
            assert!(
                response.contains("\"sump_pump\":{\"wet\":true,\"faulty\":false}"),
                "the wet return chamber is missing: {response}"
            );
            assert!(
                response.contains("\"main_tank\":{\"wet\":false,\"faulty\":true}"),
                "the faulty tank sensor is missing: {response}"
            );
            assert!(
                response.contains("\"sensors_healthy\":false"),
                "got: {response}"
            );
        })
        .await;
}
