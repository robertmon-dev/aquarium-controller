#![recursion_limit = "256"]

mod common;

use std::sync::Arc;

use serde_json::Value;
use tokio::task::LocalSet;

use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;

use common::{body, document, get, operations, parse_body, raw, start, status_of, TOKEN};

#[tokio::test]
async fn every_documented_operation_reaches_a_route() {
    LocalSet::new()
        .run_until(async {
            let addr = start(Arc::new(InMemoryTelemetryStore::new())).await;
            let doc = document();
            let operations = operations(&doc);

            assert!(!operations.is_empty());

            for operation in &operations {
                let method = operation.method.to_uppercase();
                let request = if method == "GET" {
                    get(&operation.path, Some(TOKEN))
                } else {
                    body(&method, &operation.path, Some(TOKEN), "")
                };
                let response = raw(addr, &request).await;
                let status = status_of(&response);

                assert!(
                    status != 404 && status != 405,
                    "{method} {} answered {status}: {response}",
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
            let addr = start(Arc::new(InMemoryTelemetryStore::new())).await;
            let doc = document();

            for operation in operations(&doc).iter().filter(|op| op.method == "get") {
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
