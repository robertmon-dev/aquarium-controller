use serde_json::Value;

use aquarium_core::adapters::inbound::http::openapi;

pub const METHODS: [&str; 5] = ["get", "put", "post", "patch", "delete"];

pub struct Operation {
    pub method: &'static str,
    pub template: String,
    pub path: String,
    pub spec: Value,
}

pub fn document() -> Value {
    serde_json::from_str(&openapi::json()).expect("the generator emits JSON")
}

pub fn resolve<'a>(doc: &'a Value, value: &'a Value) -> &'a Value {
    match value.get("$ref").and_then(Value::as_str) {
        Some(reference) => {
            let pointer = reference
                .strip_prefix('#')
                .unwrap_or_else(|| panic!("{reference} is not local"));
            doc.pointer(pointer)
                .unwrap_or_else(|| panic!("{reference} points nowhere"))
        }
        None => value,
    }
}

fn sample(doc: &Value, parameter: &Value) -> String {
    let schema = resolve(doc, &parameter["schema"]);
    let value = schema["enum"]
        .get(0)
        .or_else(|| parameter.get("example"))
        .unwrap_or_else(|| panic!("no enum or example for {parameter}"));

    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

pub fn operations(doc: &Value) -> Vec<Operation> {
    let paths = doc["paths"].as_object().expect("the document has paths");
    let mut found = Vec::new();

    for (template, item) in paths {
        for method in METHODS {
            let Some(spec) = item.get(method) else {
                continue;
            };

            let mut path = template.clone();
            for parameter in spec["parameters"].as_array().into_iter().flatten() {
                if parameter["in"] == "path" {
                    let name = parameter["name"].as_str().expect("a named parameter");
                    path = path.replace(&format!("{{{name}}}"), &sample(doc, parameter));
                }
            }

            assert!(
                !path.contains('{'),
                "{method} {template} leaves a path parameter undocumented"
            );

            found.push(Operation {
                method,
                template: template.clone(),
                path,
                spec: spec.clone(),
            });
        }
    }

    found
}
