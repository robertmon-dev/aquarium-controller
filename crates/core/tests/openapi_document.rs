#![recursion_limit = "256"]

mod common;

use std::collections::BTreeSet;

use serde_json::{json, Value};

use aquarium_core::adapters::inbound::http::openapi;

use common::{document, operations};

const TAGS: [&str; 9] = [
    "system",
    "telemetry",
    "calibration",
    "lighting",
    "heaters",
    "pumps",
    "reservoir",
    "co2",
    "debug",
];

fn references<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                match (key.as_str(), child) {
                    ("$ref", Value::String(target)) => found.push(target),
                    _ => references(child, found),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| references(item, found)),
        _ => {}
    }
}

#[test]
fn the_document_is_openapi_3_1_with_the_crate_version() {
    let doc = document();

    assert!(
        doc["openapi"]
            .as_str()
            .is_some_and(|v| v.starts_with("3.1")),
        "{}",
        doc["openapi"]
    );
    assert_eq!(doc["info"]["title"], "Aquarium controller API");
    assert_eq!(doc["info"]["version"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn the_server_is_a_template_for_the_device_address() {
    let doc = document();

    assert_eq!(doc["servers"][0]["url"], "http://{device}");
    assert!(doc["servers"][0]["variables"]["device"]["default"].is_string());
}

#[test]
fn requests_are_signed_with_aq1_except_the_clock() {
    let doc = document();
    let schemes = &doc["components"]["securitySchemes"];

    assert_eq!(schemes["aq1"]["type"], "apiKey");
    assert_eq!(schemes["aq1"]["in"], "header");
    assert_eq!(schemes["aq1"]["name"], "Authorization");
    assert!(schemes["bearer"].is_null());
    assert!(schemes["token"].is_null());
    assert_eq!(doc["security"], json!([{ "aq1": [] }]));
    assert_eq!(
        doc["paths"]["/api/auth/clock"]["get"]["security"],
        json!([{}])
    );
    assert!(doc["paths"]["/api/auth/clock"]["get"]["responses"]["401"].is_null());
    assert!(doc["paths"]["/api/events"]["get"]["security"].is_null());
}

#[test]
fn every_signed_operation_documents_the_rejected_signature() {
    let doc = document();

    for operation in operations(&doc)
        .into_iter()
        .filter(|operation| operation.template != "/api/auth/clock")
    {
        assert_eq!(
            operation.spec["responses"]["401"]["content"]["text/plain"]["schema"]["type"], "string",
            "{} {}",
            operation.method, operation.template
        );
    }
}

#[test]
fn every_operation_has_one_known_tag_and_a_unique_id() {
    let doc = document();
    let declared: BTreeSet<&str> = doc["tags"]
        .as_array()
        .expect("declared tags")
        .iter()
        .filter_map(|tag| tag["name"].as_str())
        .collect();
    let mut ids = BTreeSet::new();

    assert_eq!(declared, BTreeSet::from(TAGS));

    for operation in operations(&doc) {
        let tags = operation.spec["tags"]
            .as_array()
            .expect("tags on every operation");
        let label = format!("{} {}", operation.method, operation.template);

        assert_eq!(tags.len(), 1, "{label}");
        assert!(
            declared.contains(tags[0].as_str().unwrap_or_default()),
            "{label}"
        );

        let id = operation.spec["operationId"]
            .as_str()
            .expect("an operation id")
            .to_owned();
        assert!(ids.insert(id.clone()), "operation id {id} repeats");
    }
}

#[test]
fn every_reference_points_at_a_schema() {
    let doc = document();
    let mut found = Vec::new();
    references(&doc, &mut found);

    assert!(!found.is_empty());

    for target in found {
        let resolved = target
            .strip_prefix("#/components/schemas/")
            .and_then(|name| doc.pointer(&format!("/components/schemas/{name}")));
        assert!(resolved.is_some(), "{target} points nowhere");
    }
}

#[test]
fn the_json_is_stable_and_ends_with_a_newline() {
    let first = openapi::json();

    assert_eq!(first, openapi::json());
    assert!(first.ends_with("}\n"));
}

#[test]
fn nullable_fields_keep_the_typescript_optionality() {
    let doc = document();
    let schemas = &doc["components"]["schemas"];
    let required = |name: &str| -> BTreeSet<String> {
        schemas[name]["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|field| field.as_str().map(str::to_owned))
            .collect()
    };

    let co2 = required("Co2MetricsDto");
    assert!(co2.contains("current_ph"), "{co2:?}");
    assert!(!co2.contains("mode"), "{co2:?}");

    let channels = &schemas["ReservoirTelemetry"]["properties"]["channels"];
    assert!(!required("ReservoirTelemetry").contains("channels"));
    assert!(channels.get("oneOf").is_none(), "{channels}");

    let expander = &schemas["WaterLevelMetricsDto"]["properties"]["expander"];
    assert!(!required("WaterLevelMetricsDto").contains("expander"));
    assert!(expander.get("oneOf").is_none(), "{expander}");

    let reservoir = required("ReservoirSettings");
    assert!(reservoir.contains("target_tds_ppm"), "{reservoir:?}");
}

#[test]
fn every_tag_has_operations() {
    let doc = document();
    let used: BTreeSet<String> = operations(&doc)
        .iter()
        .filter_map(|operation| operation.spec["tags"][0].as_str().map(str::to_owned))
        .collect();

    assert_eq!(used, TAGS.iter().map(|tag| tag.to_string()).collect());
}
