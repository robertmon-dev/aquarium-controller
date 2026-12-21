use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::{to_bytes, Body};
use axum::http::{Method, Request as HttpRequest, StatusCode};
use axum::routing::get;
use axum::Router;
use request_signing::{digest, format_authorization, format_digest, sign, Authorization, Request};
use serde_json::Value;
use tower::ServiceExt;

use super::*;

const KEY: &str = "iron-vox-key";
const PATH: &str = "/iron-vox/settings/notifications";

fn app(writes: &Arc<SignedWrites>) -> Router {
    Router::new()
        .route(
            "/iron-vox/{*rest}",
            get(|| async { "read" })
                .patch(|body: String| async move { body })
                .post(|body: String| async move { body })
                .put(|body: String| async move { body })
                .delete(|body: String| async move { body }),
        )
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(writes),
            require_signature,
        ))
        .merge(writes.clock_router())
}

struct Write<'a> {
    key: &'a str,
    target: &'a str,
    boot: Option<[u8; BOOT_LEN]>,
    ts: u32,
    nonce: u8,
    signed_body: &'a str,
    sent_body: &'a str,
}

impl<'a> Write<'a> {
    fn new(key: &'a str) -> Self {
        Self {
            key,
            target: PATH,
            boot: None,
            ts: 0,
            nonce: 1,
            signed_body: "{}",
            sent_body: "{}",
        }
    }

    fn build(&self, writes: &SignedWrites) -> HttpRequest<Body> {
        self.build_with(writes, "PATCH")
    }

    fn build_with(&self, writes: &SignedWrites, method: &str) -> HttpRequest<Body> {
        let boot = self.boot.unwrap_or(writes.boot);
        let request = Request {
            method,
            target: self.target,
            boot,
            ts: self.ts,
            nonce: [self.nonce; NONCE_LEN],
            digest: digest(self.signed_body.as_bytes()),
        };
        let auth = Authorization {
            boot,
            ts: self.ts,
            nonce: request.nonce,
            sig: sign(self.key.as_bytes(), &request),
        };
        HttpRequest::builder()
            .method(method)
            .uri(self.target)
            .header("authorization", format_authorization(&auth))
            .header("content-digest", format_digest(&request.digest))
            .body(Body::from(self.sent_body.to_owned()))
            .expect("request")
    }
}

async fn send(app: Router, request: HttpRequest<Body>) -> (StatusCode, String) {
    let response = app.oneshot(request).await.expect("response");
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, String::from_utf8_lossy(&body).into_owned())
}

async fn status(app: Router, request: HttpRequest<Body>) -> StatusCode {
    send(app, request).await.0
}

#[tokio::test]
async fn reads_stay_open() {
    let writes = SignedWrites::new(KEY.to_owned());
    let request = HttpRequest::get(PATH).body(Body::empty()).expect("request");
    assert_eq!(status(app(&writes), request).await, StatusCode::OK);
}

#[tokio::test]
async fn the_clock_reports_the_boot_id_and_seconds_since_start() {
    let writes = SignedWrites::new(KEY.to_owned());
    let request = HttpRequest::get(CLOCK_PATH)
        .body(Body::empty())
        .expect("request");
    let (code, body) = send(app(&writes), request).await;
    assert_eq!(code, StatusCode::OK);
    let clock: Value = serde_json::from_str(&body).expect("json");
    assert_eq!(clock["boot"], encode_hex(&writes.boot));
    assert!(clock["now"].as_u64().expect("seconds") <= 1);
}

#[tokio::test]
async fn the_clock_is_served_without_a_key() {
    let writes = SignedWrites::new(String::new());
    let request = HttpRequest::get(CLOCK_PATH)
        .body(Body::empty())
        .expect("request");
    assert_eq!(status(app(&writes), request).await, StatusCode::OK);
}

#[test]
fn every_instance_draws_its_own_boot_id() {
    let first = SignedWrites::new(KEY.to_owned());
    let second = SignedWrites::new(KEY.to_owned());
    assert_ne!(first.boot, second.boot);
}

#[tokio::test]
async fn a_signed_write_passes_with_its_body_intact() {
    let writes = SignedWrites::new(KEY.to_owned());
    let request = Write::new(KEY).build(&writes);
    assert_eq!(
        send(app(&writes), request).await,
        (StatusCode::OK, "{}".to_owned())
    );
}

#[tokio::test]
async fn the_signed_target_includes_the_query() {
    let writes = SignedWrites::new(KEY.to_owned());
    let mut write = Write::new(KEY);
    write.target = "/iron-vox/incidents/3?limit=1";
    assert_eq!(
        status(app(&writes), write.build(&writes)).await,
        StatusCode::OK
    );
    let mut forged = Write::new(KEY);
    forged.nonce = 2;
    let mut request = forged.build(&writes);
    *request.uri_mut() = "/iron-vox/incidents/3?limit=2".parse().expect("uri");
    assert_eq!(
        send(app(&writes), request).await,
        (StatusCode::UNAUTHORIZED, "unauthorized\n".to_owned())
    );
}

#[tokio::test]
async fn an_unsigned_write_is_unauthorized() {
    let writes = SignedWrites::new(KEY.to_owned());
    let request = HttpRequest::patch(PATH)
        .body(Body::from("{}"))
        .expect("request");
    assert_eq!(
        send(app(&writes), request).await,
        (StatusCode::UNAUTHORIZED, "unauthorized\n".to_owned())
    );
}

#[tokio::test]
async fn a_bearer_token_is_not_a_signature() {
    let writes = SignedWrites::new(KEY.to_owned());
    let request = HttpRequest::patch(PATH)
        .header("authorization", format!("Bearer {KEY}"))
        .body(Body::from("{}"))
        .expect("request");
    assert_eq!(
        status(app(&writes), request).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_write_signed_with_another_key_is_unauthorized() {
    let writes = SignedWrites::new(KEY.to_owned());
    let request = Write::new("device-control-key").build(&writes);
    assert_eq!(
        send(app(&writes), request).await,
        (StatusCode::UNAUTHORIZED, "unauthorized\n".to_owned())
    );
}

#[tokio::test]
async fn a_stale_write_is_reported_as_stale() {
    let writes = SignedWrites::new(KEY.to_owned());
    let mut write = Write::new(KEY);
    write.ts = 500;
    assert_eq!(
        send(app(&writes), write.build(&writes)).await,
        (StatusCode::UNAUTHORIZED, "stale\n".to_owned())
    );
}

#[tokio::test]
async fn a_write_from_another_boot_is_reported_as_stale() {
    let writes = SignedWrites::new(KEY.to_owned());
    let mut write = Write::new(KEY);
    write.boot = Some([0xAB; BOOT_LEN]);
    assert_eq!(
        send(app(&writes), write.build(&writes)).await,
        (StatusCode::UNAUTHORIZED, "stale\n".to_owned())
    );
}

#[tokio::test]
async fn a_replayed_write_is_refused() {
    let writes = SignedWrites::new(KEY.to_owned());
    let write = Write::new(KEY);
    assert_eq!(
        status(app(&writes), write.build(&writes)).await,
        StatusCode::OK
    );
    assert_eq!(
        send(app(&writes), write.build(&writes)).await,
        (StatusCode::UNAUTHORIZED, "replayed\n".to_owned())
    );
}

#[tokio::test]
async fn a_swapped_body_is_refused() {
    let writes = SignedWrites::new(KEY.to_owned());
    let mut write = Write::new(KEY);
    write.signed_body = r#"{"enabled":true}"#;
    write.sent_body = r#"{"enabled":false}"#;
    assert_eq!(
        status(app(&writes), write.build(&writes)).await,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn a_swapped_body_does_not_burn_the_nonce() {
    let writes = SignedWrites::new(KEY.to_owned());
    let mut swapped = Write::new(KEY);
    swapped.signed_body = "{}";
    swapped.sent_body = "[]";
    assert_eq!(
        status(app(&writes), swapped.build(&writes)).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        status(app(&writes), Write::new(KEY).build(&writes)).await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn an_oversized_body_is_refused() {
    let writes = SignedWrites::new(KEY.to_owned());
    let big = "x".repeat(64 * 1024 + 1);
    let mut write = Write::new(KEY);
    write.signed_body = &big;
    write.sent_body = &big;
    assert_eq!(
        status(app(&writes), write.build(&writes)).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[tokio::test]
async fn writes_are_disabled_without_a_key() {
    let writes = SignedWrites::new(String::new());
    let request = Write::new("").build(&writes);
    assert_eq!(
        status(app(&writes), request).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn a_full_nonce_cache_answers_busy_until_entries_age_out() {
    let writes = SignedWrites::new(KEY.to_owned());
    let start = Instant::now();
    for index in 0..MAX_NONCES {
        let mut nonce = [0u8; NONCE_LEN];
        nonce[..8].copy_from_slice(&(index as u64).to_le_bytes());
        assert_eq!(writes.remember(nonce, start), Ok(()));
    }
    assert_eq!(writes.remember([0xFF; NONCE_LEN], start), Err(Denied::Busy));
    let later = start + RETAIN + Duration::from_secs(1);
    assert_eq!(writes.remember([0xFF; NONCE_LEN], later), Ok(()));
}

#[tokio::test]
async fn a_full_nonce_cache_answers_service_unavailable() {
    let writes = SignedWrites::new(KEY.to_owned());
    let now = Instant::now();
    for index in 0..MAX_NONCES {
        let mut nonce = [0u8; NONCE_LEN];
        nonce[..8].copy_from_slice(&(index as u64).to_le_bytes());
        writes.remember(nonce, now).expect("room");
    }
    let mut write = Write::new(KEY);
    write.nonce = 0xEE;
    assert_eq!(
        status(app(&writes), write.build(&writes)).await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

struct Broken;

impl http_body::Body for Broken {
    type Data = axum::body::Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        std::task::Poll::Ready(Some(Err(std::io::Error::other("connection reset"))))
    }
}

#[tokio::test]
async fn a_body_that_cannot_be_read_is_a_bad_request() {
    let writes = SignedWrites::new(KEY.to_owned());
    let request = HttpRequest::patch(PATH)
        .body(Body::new(Broken))
        .expect("request");
    assert_eq!(status(app(&writes), request).await, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn empty_bodied_writes_need_a_signature_too() {
    for method in ["POST", "PUT", "DELETE"] {
        let writes = SignedWrites::new(KEY.to_owned());
        let mut write = Write::new(KEY);
        write.signed_body = "";
        write.sent_body = "";
        assert_eq!(
            status(app(&writes), write.build_with(&writes, method)).await,
            StatusCode::OK,
            "{method} signed"
        );
        let unsigned = HttpRequest::builder()
            .method(method)
            .uri(PATH)
            .body(Body::empty())
            .expect("request");
        assert_eq!(
            status(app(&writes), unsigned).await,
            StatusCode::UNAUTHORIZED,
            "{method} unsigned"
        );
    }
}

#[tokio::test]
async fn head_and_options_pass_through_unsigned() {
    let writes = SignedWrites::new(KEY.to_owned());
    for method in [Method::HEAD, Method::OPTIONS] {
        let request = HttpRequest::builder()
            .method(method.clone())
            .uri(PATH)
            .body(Body::empty())
            .expect("request");
        let app = Router::new()
            .route(
                PATH,
                get(|| async { "read" }).options(|| async { "options" }),
            )
            .layer(axum::middleware::from_fn_with_state(
                Arc::clone(&writes),
                require_signature,
            ));
        assert_eq!(status(app, request).await, StatusCode::OK, "{method}");
    }
}

#[tokio::test]
async fn a_missing_content_digest_is_unauthorized() {
    let writes = SignedWrites::new(KEY.to_owned());
    let mut request = Write::new(KEY).build(&writes);
    request.headers_mut().remove("content-digest");
    assert_eq!(
        send(app(&writes), request).await,
        (StatusCode::UNAUTHORIZED, "unauthorized\n".to_owned())
    );
}
