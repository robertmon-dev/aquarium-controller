#![recursion_limit = "256"]

mod common;

use std::sync::Arc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::LocalSet;

use aquarium_core::adapters::inbound::http::{self, scratch::SCRATCH_BYTES};
use aquarium_core::adapters::outbound::memory::InMemoryTelemetryStore;
use aquarium_core::domain::metrics::TankTelemetryDto;
use aquarium_core::ports::outbound::TelemetrySink;

use request_signing::{open_event, open_response, response_key, SEAL_NONCE_LEN, TAG_LEN};

use common::{
    auth_lines, body, config, dechunk, get, raw, raw_wire, request_nonce, response_body,
    signed_get, start, start_with_config, Signing, OVERRIDE_PATH, READ_TOKEN, TOKEN,
};

fn store() -> Arc<InMemoryTelemetryStore> {
    Arc::new(InMemoryTelemetryStore::new())
}

const SEAL_OVERHEAD: usize = SEAL_NONCE_LEN + 2 + TAG_LEN;

fn sealed_payload(wire: &[u8]) -> Vec<u8> {
    let split = wire
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("head");
    dechunk(&wire[split + 4..])
}

async fn open_with(addr: std::net::SocketAddr, request: &str, key: &str) -> Option<(u16, Vec<u8>)> {
    let nonce = request_nonce(request).expect("signed");
    let sealed = sealed_payload(&raw_wire(addr, request).await);
    open_response(&response_key(key.as_bytes()), &nonce, &sealed)
}

fn tiny_scratch(len: usize) -> Box<[u8]> {
    let len = if len == SCRATCH_BYTES { 64 } else { len };
    vec![0; len].into_boxed_slice()
}

#[tokio::test]
async fn the_clock_route_needs_no_signature() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let response = raw(
                addr,
                "GET /api/auth/clock HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            )
            .await;
            assert!(response.starts_with("HTTP/1.1 200"), "got: {response}");
            let clock: serde_json::Value =
                serde_json::from_str(response_body(&response)).expect("json");
            assert_eq!(clock["boot"], "b007000000000001");
            assert!(clock["now"].as_u64().is_some(), "got: {clock}");
        })
        .await;
}

#[tokio::test]
async fn a_signed_request_is_answered() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let response = raw(addr, &get("/api/telemetry", Some(TOKEN))).await;
            assert!(response.starts_with("HTTP/1.1 200"), "got: {response}");
        })
        .await;
}

#[tokio::test]
async fn an_old_timestamp_is_answered_with_stale() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let signing = Signing {
                ts: 1000,
                ..Signing::fresh()
            };
            let response = raw(addr, &signed_get("/api/telemetry", TOKEN, &signing)).await;
            assert!(response.starts_with("HTTP/1.1 401"), "got: {response}");
            assert_eq!(response_body(&response), "stale\n");
        })
        .await;
}

#[tokio::test]
async fn another_boot_is_answered_with_stale() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let signing = Signing {
                boot: [0; 8],
                ..Signing::fresh()
            };
            let response = raw(addr, &signed_get("/api/telemetry", TOKEN, &signing)).await;
            assert_eq!(response_body(&response), "stale\n", "got: {response}");
        })
        .await;
}

#[tokio::test]
async fn a_replayed_request_is_answered_with_replayed() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = get("/api/telemetry", Some(TOKEN));
            assert!(raw(addr, &request).await.starts_with("HTTP/1.1 200"));
            let replay = raw(addr, &request).await;
            assert!(replay.starts_with("HTTP/1.1 401"), "got: {replay}");
            assert_eq!(response_body(&replay), "replayed\n");
        })
        .await;
}

#[tokio::test]
async fn a_stale_request_is_sealed_on_the_wire() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let signing = Signing {
                ts: 1000,
                ..Signing::fresh()
            };
            let request = signed_get("/api/telemetry", TOKEN, &signing);
            let wire = raw_wire(addr, &request).await;
            let head = String::from_utf8_lossy(&wire).into_owned();
            assert!(head.contains("application/octet-stream"), "got: {head}");
            assert!(!head.contains("stale"), "plaintext leaked: {head}");
            let nonce = request_nonce(&request).expect("signed");
            let (status, body) = open_response(
                &response_key(TOKEN.as_bytes()),
                &nonce,
                &sealed_payload(&wire),
            )
            .expect("opens under the key");
            assert_eq!(status, 401);
            assert_eq!(body, b"stale\n");
        })
        .await;
}

#[tokio::test]
async fn a_replayed_request_is_sealed_on_the_wire() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = get("/api/telemetry", Some(READ_TOKEN));
            assert!(raw(addr, &request).await.starts_with("HTTP/1.1 200"));
            let wire = raw_wire(addr, &request).await;
            let head = String::from_utf8_lossy(&wire).into_owned();
            assert!(head.contains("application/octet-stream"), "got: {head}");
            assert!(!head.contains("replayed"), "plaintext leaked: {head}");
            let nonce = request_nonce(&request).expect("signed");
            let (status, body) = open_response(
                &response_key(READ_TOKEN.as_bytes()),
                &nonce,
                &sealed_payload(&wire),
            )
            .expect("opens under the read key");
            assert_eq!(status, 401);
            assert_eq!(body, b"replayed\n");
        })
        .await;
}

#[tokio::test]
async fn a_bad_signature_is_answered_in_plain_text() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = get("/api/telemetry", Some("not-a-key"));
            let wire = raw_wire(addr, &request).await;
            let text = String::from_utf8_lossy(&wire).into_owned();
            assert!(text.starts_with("HTTP/1.1 401"), "got: {text}");
            assert!(!text.contains("application/octet-stream"), "got: {text}");
            assert_eq!(response_body(&text), "unauthorized\n");
        })
        .await;
}

#[tokio::test]
async fn the_read_token_reads() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let response = raw(addr, &get("/api/telemetry", Some(READ_TOKEN))).await;
            assert!(response.starts_with("HTTP/1.1 200"), "got: {response}");
        })
        .await;
}

#[tokio::test]
async fn the_read_token_cannot_write() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = body(
                "PUT",
                OVERRIDE_PATH,
                Some(READ_TOKEN),
                r#"{"target":{"profile":"off"}}"#,
            );
            let response = raw(addr, &request).await;
            assert!(response.starts_with("HTTP/1.1 403"), "got: {response}");
        })
        .await;
}

#[tokio::test]
async fn a_body_swapped_after_signing_is_refused() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let signed = r#"{"target":{"profile":"moonlight"},"duration_s":60}"#;
            let swapped = r#"{"target":{"profile":"daylight"},"duration_s":60}"#;
            let request = format!(
                "PUT {OVERRIDE_PATH} HTTP/1.1\r\nHost: localhost\r\n{}\
                 Content-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{swapped}",
                auth_lines(
                    TOKEN,
                    "PUT",
                    OVERRIDE_PATH,
                    signed.as_bytes(),
                    &Signing::fresh()
                ),
                swapped.len()
            );
            let response = raw(addr, &request).await;
            assert!(response.starts_with("HTTP/1.1 400"), "got: {response}");
            assert!(
                response_body(&response).contains("does not match Content-Digest"),
                "got: {response}"
            );
        })
        .await;
}

#[tokio::test]
async fn responses_are_sealed_on_the_wire() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let wire =
                String::from_utf8_lossy(&raw_wire(addr, &get("/api/telemetry", Some(TOKEN))).await)
                    .into_owned();
            assert!(wire.starts_with("HTTP/1.1 200"), "got: {wire}");
            assert!(
                wire.contains("Content-Type: application/octet-stream"),
                "got: {wire}"
            );
            assert!(wire.contains("Transfer-Encoding: chunked"), "got: {wire}");
            assert!(!wire.contains("uptime_seconds"), "plaintext leaked: {wire}");
        })
        .await;
}

#[tokio::test]
async fn a_sealed_response_opens_only_for_its_own_request() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = get("/api/telemetry", Some(TOKEN));
            let nonce = request_nonce(&request).expect("signed");
            let sealed = sealed_payload(&raw_wire(addr, &request).await);
            let key = response_key(TOKEN.as_bytes());
            let (status, body) = open_response(&key, &nonce, &sealed).expect("opens");
            assert_eq!(status, 200);
            let snapshot: serde_json::Value = serde_json::from_slice(&body).expect("json");
            assert!(snapshot["system_health"].is_object(), "got: {snapshot}");
            assert_eq!(open_response(&key, &[0; 16], &sealed), None);
            assert_eq!(
                open_response(&response_key(READ_TOKEN.as_bytes()), &nonce, &sealed),
                None
            );
        })
        .await;
}

#[tokio::test]
async fn no_content_goes_out_as_200_and_opens_as_204() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = body("DELETE", OVERRIDE_PATH, Some(TOKEN), "");
            let wire = String::from_utf8_lossy(&raw_wire(addr, &request).await).into_owned();
            assert!(wire.starts_with("HTTP/1.1 200"), "got: {wire}");
            let again = body("DELETE", OVERRIDE_PATH, Some(TOKEN), "");
            let response = raw(addr, &again).await;
            assert!(response.starts_with("HTTP/1.1 204"), "got: {response}");
        })
        .await;
}

#[tokio::test]
async fn a_refusal_to_the_read_token_is_sealed_too() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = body(
                "PUT",
                OVERRIDE_PATH,
                Some(READ_TOKEN),
                r#"{"target":{"profile":"off"}}"#,
            );
            let nonce = request_nonce(&request).expect("signed");
            let wire = raw_wire(addr, &request).await;
            let head = String::from_utf8_lossy(&wire).into_owned();
            assert!(head.contains("application/octet-stream"), "got: {head}");
            let sealed = sealed_payload(&wire);
            let (status, _) = open_response(&response_key(READ_TOKEN.as_bytes()), &nonce, &sealed)
                .expect("opens under the read key");
            assert_eq!(status, 403);
            assert_eq!(
                open_response(&response_key(TOKEN.as_bytes()), &nonce, &sealed),
                None
            );
        })
        .await;
}

#[tokio::test]
async fn a_read_key_response_opens_only_under_the_read_key() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = get("/api/telemetry", Some(READ_TOKEN));
            let nonce = request_nonce(&request).expect("signed");
            let sealed = sealed_payload(&raw_wire(addr, &request).await);
            let (status, body) =
                open_response(&response_key(READ_TOKEN.as_bytes()), &nonce, &sealed)
                    .expect("opens under the read key");
            assert_eq!(status, 200);
            let snapshot: serde_json::Value = serde_json::from_slice(&body).expect("json");
            assert!(snapshot["system_health"].is_object(), "got: {snapshot}");
            assert_eq!(
                open_response(&response_key(TOKEN.as_bytes()), &nonce, &sealed),
                None
            );
        })
        .await;
}

#[tokio::test]
async fn a_non_get_to_the_event_stream_is_sealed() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = body("POST", "/api/events", Some(TOKEN), "{}");
            let wire = String::from_utf8_lossy(&raw_wire(addr, &request).await).into_owned();
            assert!(wire.contains("application/octet-stream"), "got: {wire}");
            assert!(!wire.contains("text/event-stream"), "got: {wire}");
            let (status, _) =
                open_with(addr, &body("POST", "/api/events", Some(TOKEN), "{}"), TOKEN)
                    .await
                    .expect("opens");
            assert!(status >= 400, "got: {status}");
        })
        .await;
}

#[tokio::test]
async fn the_largest_responses_fit_the_scratch_buffer_with_margin() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let budget = (SCRATCH_BYTES - SEAL_OVERHEAD) * 7 / 10;
            let (status, telemetry) = open_with(addr, &get("/api/telemetry", Some(TOKEN)), TOKEN)
                .await
                .expect("telemetry opens");
            assert_eq!(status, 200);
            assert!(
                telemetry.len() < budget,
                "telemetry is {} bytes, budget {budget}",
                telemetry.len()
            );
            let mut largest = 0;
            for month in 1..=12 {
                let path = format!("/api/lighting/schedule/{month}");
                let (status, schedule) = open_with(addr, &get(&path, Some(TOKEN)), TOKEN)
                    .await
                    .expect("schedule opens");
                assert_eq!(status, 200, "month {month}");
                serde_json::from_slice::<serde_json::Value>(&schedule).expect("schedule is json");
                largest = largest.max(schedule.len());
            }
            assert!(
                largest < budget,
                "largest schedule is {largest} bytes, budget {budget}"
            );
        })
        .await;
}

#[tokio::test]
async fn a_response_larger_than_the_scratch_buffer_opens_as_500() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_config(http::HttpConfig {
                scratch: tiny_scratch,
                ..config()
            })
            .await;
            let (status, body) = open_with(addr, &get("/api/telemetry", Some(TOKEN)), TOKEN)
                .await
                .expect("opens");
            assert_eq!(status, 500);
            assert_eq!(body, b"response too large\n");
        })
        .await;
}

fn sealed_events(wire: &[u8]) -> Vec<Vec<u8>> {
    let Some(split) = wire.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Vec::new();
    };
    String::from_utf8_lossy(&wire[split + 4..])
        .split_inclusive('\n')
        .filter(|line| line.ends_with('\n'))
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|data| STANDARD.decode(data.trim()).expect("event data is base64"))
        .collect()
}

async fn read_until_events(stream: &mut TcpStream, wire: &mut Vec<u8>, count: usize) {
    let mut chunk = [0u8; 4096];
    while sealed_events(wire).len() < count {
        let read = stream.read(&mut chunk).await.expect("read");
        assert_ne!(read, 0, "stream closed before {count} events");
        wire.extend_from_slice(&chunk[..read]);
    }
}

#[tokio::test]
async fn events_are_sealed_on_the_wire() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let wire =
                String::from_utf8_lossy(&raw_wire(addr, &get("/api/events", Some(TOKEN))).await)
                    .into_owned();
            assert!(
                wire.contains("Content-Type: text/event-stream"),
                "got: {wire}"
            );
            assert!(!wire.contains("application/octet-stream"), "got: {wire}");
            assert!(wire.contains("event:telemetry"), "got: {wire}");
            assert!(!wire.contains("uptime_seconds"), "plaintext leaked: {wire}");

            let opened = raw(addr, &get("/api/events", Some(TOKEN))).await;
            let data = opened
                .lines()
                .find_map(|line| line.strip_prefix("data:"))
                .expect("one event");
            let snapshot: serde_json::Value = serde_json::from_str(data).expect("json");
            assert!(snapshot["system_health"].is_object(), "got: {snapshot}");
        })
        .await;
}

#[tokio::test]
async fn consecutive_events_open_under_consecutive_sequence_numbers() {
    LocalSet::new()
        .run_until(async {
            let store = store();
            let addr = start(Arc::clone(&store)).await;
            let request = get("/api/events", Some(TOKEN));
            let nonce = request_nonce(&request).expect("signed");

            let events = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                let mut stream = TcpStream::connect(addr).await.expect("connect");
                stream.write_all(request.as_bytes()).await.expect("write");
                let mut wire = Vec::new();
                read_until_events(&mut stream, &mut wire, 1).await;
                let mut next = TankTelemetryDto::empty();
                next.system_health.uptime_seconds = 4242;
                store.publish(next);
                read_until_events(&mut stream, &mut wire, 2).await;
                sealed_events(&wire)
            })
            .await
            .expect("two events within the deadline");
            assert_eq!(events.len(), 2, "got {} events", events.len());

            let key = response_key(TOKEN.as_bytes());
            let first = open_event(&key, &nonce, 0, &events[0]).expect("first opens as 0");
            let second = open_event(&key, &nonce, 1, &events[1]).expect("second opens as 1");
            let first: serde_json::Value = serde_json::from_slice(&first).expect("json");
            let second: serde_json::Value = serde_json::from_slice(&second).expect("json");
            assert_eq!(first["system_health"]["uptime_seconds"], 0);
            assert_eq!(second["system_health"]["uptime_seconds"], 4242);

            assert_eq!(open_event(&key, &nonce, 1, &events[0]), None);
            assert_eq!(open_event(&key, &nonce, 0, &events[1]), None);
            assert_eq!(open_event(&key, &[0; 16], 0, &events[0]), None);
        })
        .await;
}

#[tokio::test]
async fn the_read_token_streams_events() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let opened = raw(addr, &get("/api/events", Some(READ_TOKEN))).await;
            assert!(opened.contains("data:{"), "got: {opened}");
        })
        .await;
}

#[tokio::test]
async fn a_read_key_event_opens_only_under_the_read_key() {
    LocalSet::new()
        .run_until(async {
            let addr = start(store()).await;
            let request = get("/api/events", Some(READ_TOKEN));
            let nonce = request_nonce(&request).expect("signed");
            let events = sealed_events(&raw_wire(addr, &request).await);
            assert!(!events.is_empty(), "no event arrived");
            assert!(
                open_event(&response_key(READ_TOKEN.as_bytes()), &nonce, 0, &events[0]).is_some()
            );
            assert_eq!(
                open_event(&response_key(TOKEN.as_bytes()), &nonce, 0, &events[0]),
                None
            );
        })
        .await;
}

#[tokio::test]
async fn an_event_that_does_not_fit_the_scratch_buffer_is_replaced_by_a_keepalive() {
    LocalSet::new()
        .run_until(async {
            let addr = start_with_config(http::HttpConfig {
                scratch: tiny_scratch,
                ..config()
            })
            .await;
            let wire = raw_wire(addr, &get("/api/events", Some(TOKEN))).await;
            let text = String::from_utf8_lossy(&wire).into_owned();
            assert!(text.contains("text/event-stream"), "got: {text}");
            assert!(text.contains("\r\n\r\n:\n\n"), "got: {text}");
            assert!(!text.contains("data:"), "got: {text}");
            assert!(!text.contains("uptime_seconds"), "got: {text}");
        })
        .await;
}
