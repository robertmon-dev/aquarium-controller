use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::routing::get;
use axum::{Json, Router};
use request_signing::{
    digest, encode_hex, parse_authorization, parse_digest, response_aad, response_key, seal_frame,
    verify, Authorization, Request, SEAL_NONCE_LEN, TAG_LEN,
};
use reqwest::Url;

use super::super::tests::payload;

pub(super) const KEY: &str = "read-key";
pub(super) const BOOT_A: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
pub(super) const BOOT_B: [u8; 8] = [8, 7, 6, 5, 4, 3, 2, 1];
pub(super) const NOW_A: u32 = 5;
pub(super) const NOW_B: u32 = 500;
const LONG_REASON: usize = 200;

#[derive(Clone, Copy)]
pub(super) enum Behaviour {
    Healthy,
    StaleOnce,
    StaleAlways,
    Replayed,
    PlainUnauthorized,
    PlainTelemetry,
    SealedWithAnotherKey,
    Oversized,
    Rebooted,
    ClockError,
    BadBootHex,
    Forbidden,
    NotJson,
}

#[derive(Clone, Default)]
pub(super) struct Seen {
    pub telemetry_calls: u32,
    pub clock_calls: u32,
    pub nonces: Vec<[u8; 16]>,
    pub signed: Vec<([u8; 8], u32)>,
    pub targets: Vec<String>,
    pub violations: Vec<String>,
}

impl Seen {
    pub fn calls(&self) -> (u32, u32) {
        (self.telemetry_calls, self.clock_calls)
    }
}

pub(super) struct Fake {
    behaviour: Behaviour,
    clock: Mutex<([u8; 8], u32)>,
    seen: Mutex<Seen>,
}

impl Fake {
    pub fn seen(&self) -> Seen {
        lock(&self.seen).clone()
    }

    fn violate(&self, message: String) -> (StatusCode, Vec<u8>) {
        lock(&self.seen).violations.push(message.clone());
        (StatusCode::BAD_REQUEST, message.into_bytes())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn sealed(key: &str, nonce: &[u8; 16], status: u16, body: &[u8]) -> Vec<u8> {
    let mut frame = vec![0u8; SEAL_NONCE_LEN + 2 + body.len() + TAG_LEN];
    frame[SEAL_NONCE_LEN..SEAL_NONCE_LEN + 2].copy_from_slice(&status.to_be_bytes());
    frame[SEAL_NONCE_LEN + 2..SEAL_NONCE_LEN + 2 + body.len()].copy_from_slice(body);
    let len = seal_frame(
        &response_key(key.as_bytes()),
        [3; 12],
        &response_aad(nonce),
        &mut frame,
        2 + body.len(),
    )
    .expect("room");
    frame.truncate(len);
    frame
}

fn inspect(
    headers: &HeaderMap,
    target: &str,
    clock: ([u8; 8], u32),
) -> Result<Authorization, String> {
    let header = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    let auth = header("authorization")
        .and_then(parse_authorization)
        .ok_or("missing or malformed Authorization")?;
    let sent_digest = header("content-digest")
        .and_then(parse_digest)
        .ok_or("missing or malformed Content-Digest")?;
    if sent_digest != digest(b"") {
        return Err("Content-Digest is not the digest of an empty body".into());
    }
    let request = Request {
        method: "GET",
        target,
        boot: auth.boot,
        ts: auth.ts,
        nonce: auth.nonce,
        digest: sent_digest,
    };
    if !verify(KEY.as_bytes(), &request, &auth.sig) {
        return Err(format!("signature does not match target {target}"));
    }
    if auth.boot == clock.0 && !(clock.1..=clock.1 + 5).contains(&auth.ts) {
        return Err(format!(
            "ts {} is not near the device time {}",
            auth.ts, clock.1
        ));
    }
    Ok(auth)
}

async fn telemetry(
    State(fake): State<Arc<Fake>>,
    uri: Uri,
    headers: HeaderMap,
) -> (StatusCode, Vec<u8>) {
    let target = uri
        .path_and_query()
        .map(|target| target.as_str().to_owned())
        .unwrap_or_default();
    let clock = *lock(&fake.clock);
    let auth = match inspect(&headers, &target, clock) {
        Ok(auth) => auth,
        Err(violation) => return fake.violate(violation),
    };
    let call = {
        let mut seen = lock(&fake.seen);
        seen.telemetry_calls += 1;
        seen.nonces.push(auth.nonce);
        seen.signed.push((auth.boot, auth.ts));
        seen.targets.push(target);
        seen.telemetry_calls
    };
    let stale = (
        StatusCode::UNAUTHORIZED,
        sealed(KEY, &auth.nonce, 401, b"stale\n"),
    );
    if auth.boot != clock.0 {
        return match fake.behaviour {
            Behaviour::Rebooted => stale,
            _ => fake.violate(format!("unexpected boot {:?}", auth.boot)),
        };
    }
    let healthy = payload(false, None).into_bytes();
    let ok = |body: &[u8]| (StatusCode::OK, sealed(KEY, &auth.nonce, 200, body));
    match fake.behaviour {
        Behaviour::Healthy | Behaviour::Rebooted => ok(&healthy),
        Behaviour::StaleOnce if call == 1 => stale,
        Behaviour::StaleOnce => ok(&healthy),
        Behaviour::StaleAlways => stale,
        Behaviour::Replayed => (
            StatusCode::UNAUTHORIZED,
            sealed(KEY, &auth.nonce, 401, b"replayed\n"),
        ),
        Behaviour::PlainUnauthorized => (StatusCode::UNAUTHORIZED, b"unauthorized\n".to_vec()),
        Behaviour::PlainTelemetry => (StatusCode::OK, healthy),
        Behaviour::SealedWithAnotherKey => (
            StatusCode::OK,
            sealed("another-key", &auth.nonce, 200, &healthy),
        ),
        Behaviour::Oversized => ok(&vec![b' '; 16 * 1024 + 1]),
        Behaviour::Forbidden => {
            let mut reason = b"forbidden\x07 ".to_vec();
            reason.extend(std::iter::repeat_n(b'a', LONG_REASON));
            (
                StatusCode::FORBIDDEN,
                sealed(KEY, &auth.nonce, 403, &reason),
            )
        }
        Behaviour::NotJson => ok(b"this is not json"),
        Behaviour::ClockError | Behaviour::BadBootHex => ok(&healthy),
    }
}

async fn clock(State(fake): State<Arc<Fake>>) -> (StatusCode, Json<serde_json::Value>) {
    let calls = {
        let mut seen = lock(&fake.seen);
        seen.clock_calls += 1;
        seen.clock_calls
    };
    let (boot, now) = *lock(&fake.clock);
    if calls == 1 && matches!(fake.behaviour, Behaviour::Rebooted) {
        *lock(&fake.clock) = (BOOT_B, NOW_B);
    }
    match fake.behaviour {
        Behaviour::ClockError => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": "clock unavailable" })),
        ),
        Behaviour::BadBootHex => (
            StatusCode::OK,
            Json(serde_json::json!({ "boot": "not-hex", "now": now })),
        ),
        _ => (
            StatusCode::OK,
            Json(serde_json::json!({ "boot": encode_hex(&boot), "now": now })),
        ),
    }
}

pub(super) async fn controller(behaviour: Behaviour) -> (Url, Arc<Fake>) {
    let fake = Arc::new(Fake {
        behaviour,
        clock: Mutex::new((BOOT_A, NOW_A)),
        seen: Mutex::new(Seen::default()),
    });
    let app = Router::new()
        .route("/api/auth/clock", get(clock))
        .route("/api/telemetry", get(telemetry))
        .with_state(Arc::clone(&fake));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
    let endpoint = Url::parse(&format!("http://{addr}/api/telemetry")).expect("url");
    (endpoint, fake)
}
