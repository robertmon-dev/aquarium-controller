#![recursion_limit = "256"]

use std::fs;
use std::path::Path;

const PLAIN_EXTRACTOR_PREFIX: &str = "Json(";
const PLAIN_EXTRACTOR_MARKER: &str = "): Json<";

fn is_plain_json_extractor(line: &str) -> bool {
    line.match_indices(PLAIN_EXTRACTOR_PREFIX)
        .any(|(start, _)| {
            let before_ok = line[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
            let rest = &line[start + PLAIN_EXTRACTOR_PREFIX.len()..];
            let Some(end) = rest.find(PLAIN_EXTRACTOR_MARKER) else {
                return false;
            };
            let binding = &rest[..end];
            before_ok
                && !binding.is_empty()
                && binding.chars().all(|c| c.is_ascii_lowercase() || c == '_')
        })
}

#[test]
fn handlers_extract_bodies_with_signed_json() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/adapters/inbound/http/handlers");
    let mut offenders = Vec::new();
    for entry in fs::read_dir(&dir).expect("handlers directory") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("readable source");
        for (index, line) in source.lines().enumerate() {
            if is_plain_json_extractor(line) {
                offenders.push(format!("{}:{}: {}", path.display(), index + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "plain Json extractors found, use SignedJson:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn the_matcher_tells_plain_and_signed_extractors_apart() {
    assert!(is_plain_json_extractor("    Json(request): Json<Foo>,"));
    assert!(!is_plain_json_extractor(
        "    SignedJson(request): SignedJson<Foo>,"
    ));
    assert!(!is_plain_json_extractor(
        ") -> Result<Json<Foo>, Rejection> {"
    ));
}
