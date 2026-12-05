#![recursion_limit = "256"]

mod common;

use std::sync::Arc;

use serde_json::Value;
use tokio::task::LocalSet;

use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;

use common::{
    body, debug_service, document, get, operations, parse_body, raw, start, start_debug, status_of,
    DebugBench, Operation, TOKEN,
};

fn is_debug(operation: &Operation) -> bool {
    operation.spec["tags"][0] == "debug"
}

fn request(operation: &Operation) -> String {
    let method = operation.method.to_uppercase();
    if method == "GET" {
        get(&operation.path, Some(TOKEN))
    } else {
        body(&method, &operation.path, Some(TOKEN), "")
    }
}

#[tokio::test]
async fn every_documented_operation_reaches_a_route() {
    LocalSet::new()
        .run_until(async {
            let normal = start(Arc::new(InMemoryTelemetryStore::new())).await;
            let debug = start_debug(debug_service(DebugBench::default())).await;
            let doc = document();
            let operations = operations(&doc);

            assert!(!operations.is_empty());
            assert!(operations.iter().any(is_debug));

            for operation in &operations {
                let addr = if is_debug(operation) { debug } else { normal };
                let response = raw(addr, &request(operation)).await;
                let status = status_of(&response);

                assert!(
                    status != 404 && status != 405,
                    "{} {} answered {status}: {response}",
                    operation.method,
                    operation.path
                );
            }
        })
        .await;
}

#[tokio::test]
async fn every_get_response_matches_its_documented_schema() {
    LocalSet::new()
        .run_until(async {
            let normal = start(Arc::new(InMemoryTelemetryStore::new())).await;
            let debug = start_debug(debug_service(DebugBench::default())).await;
            let doc = document();

            for operation in operations(&doc).iter().filter(|op| op.method == "get") {
                let addr = if is_debug(operation) { debug } else { normal };
                let responses = &operation.spec["responses"];
                let Some(schema) =
                    responses["200"]["content"]["application/json"]["schema"].as_object()
                else {
                    continue;
                };

                let response = raw(addr, &get(&operation.path, Some(TOKEN))).await;
                let status = status_of(&response);

                if status == 204 {
                    assert!(responses.get("204").is_some(), "GET {}", operation.path);
                    continue;
                }
                assert_eq!(status, 200, "GET {}: {response}", operation.path);

                let mut root = schema.clone();
                root.insert("components".to_owned(), doc["components"].clone());
                let validator = jsonschema::validator_for(&Value::Object(root))
                    .expect("the documented schema compiles");
                let payload: Value = parse_body(&response);
                let errors: Vec<String> = validator
                    .iter_errors(&payload)
                    .map(|error| format!("{error} at {}", error.instance_path()))
                    .collect();

                assert!(
                    errors.is_empty(),
                    "GET {} does not match its schema: {errors:#?}\n{payload:#}",
                    operation.path
                );
            }
        })
        .await;
}

#[tokio::test]
async fn the_normal_router_answers_no_debug_operation() {
    LocalSet::new()
        .run_until(async {
            let addr = start(Arc::new(InMemoryTelemetryStore::new())).await;
            let doc = document();

            for operation in operations(&doc).iter().filter(|op| is_debug(op)) {
                let response = raw(addr, &request(operation)).await;

                assert_eq!(
                    status_of(&response),
                    404,
                    "{} {}: {response}",
                    operation.method,
                    operation.path
                );
            }
        })
        .await;
}
