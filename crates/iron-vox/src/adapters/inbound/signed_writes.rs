use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use http_body_util::LengthLimitError;
use request_signing::{
    digest, encode_hex, parse_authorization, parse_digest, verify, BOOT_LEN, NONCE_LEN,
};
use serde::Serialize;

pub const CLOCK_PATH: &str = "/iron-vox/auth/clock";
const WINDOW_S: u64 = 30;
const RETAIN: Duration = Duration::from_secs(60);
const MAX_NONCES: usize = 4096;
const BODY_LIMIT: usize = 64 * 1024;

pub struct SignedWrites {
    key: String,
    boot: [u8; BOOT_LEN],
    started: Instant,
    nonces: Mutex<HashMap<[u8; NONCE_LEN], Instant>>,
}

#[derive(Serialize)]
struct ClockDto {
    boot: String,
    now: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Denied {
    Unavailable,
    Unauthorized,
    Stale,
    Replayed,
    BodyMismatch,
    Busy,
}

impl IntoResponse for Denied {
    fn into_response(self) -> Response {
        match self {
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "writes are disabled: IRON_VOX_TOKEN is empty\n",
            ),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized\n"),
            Self::Stale => (StatusCode::UNAUTHORIZED, "stale\n"),
            Self::Replayed => (StatusCode::UNAUTHORIZED, "replayed\n"),
            Self::BodyMismatch => (
                StatusCode::BAD_REQUEST,
                "body does not match Content-Digest\n",
            ),
            Self::Busy => (
                StatusCode::SERVICE_UNAVAILABLE,
                "too many writes in flight, retry\n",
            ),
        }
        .into_response()
    }
}

impl SignedWrites {
    pub fn new(key: String) -> Arc<Self> {
        let mut boot = [0u8; BOOT_LEN];
        getrandom::fill(&mut boot).expect("the system random source is available");
        Arc::new(Self {
            key,
            boot,
            started: Instant::now(),
            nonces: Mutex::new(HashMap::new()),
        })
    }

    pub fn clock_router(self: &Arc<Self>) -> Router {
        let writes = Arc::clone(self);
        Router::new().route(
            CLOCK_PATH,
            get(move || {
                let writes = Arc::clone(&writes);
                async move { Json(writes.clock()) }
            }),
        )
    }

    fn now(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    fn clock(&self) -> ClockDto {
        ClockDto {
            boot: encode_hex(&self.boot),
            now: self.now(),
        }
    }

    fn authorize(
        &self,
        method: &Method,
        target: &str,
        authorization: Option<&str>,
        content_digest: Option<&str>,
        body: &[u8],
    ) -> Result<(), Denied> {
        if self.key.is_empty() {
            return Err(Denied::Unavailable);
        }
        let auth = authorization
            .and_then(parse_authorization)
            .ok_or(Denied::Unauthorized)?;
        let claimed = content_digest
            .and_then(parse_digest)
            .ok_or(Denied::Unauthorized)?;
        let request = request_signing::Request {
            method: method.as_str(),
            target,
            boot: auth.boot,
            ts: auth.ts,
            nonce: auth.nonce,
            digest: claimed,
        };
        if !verify(self.key.as_bytes(), &request, &auth.sig) {
            return Err(Denied::Unauthorized);
        }
        if auth.boot != self.boot || self.now().abs_diff(u64::from(auth.ts)) > WINDOW_S {
            return Err(Denied::Stale);
        }
        if digest(body) != claimed {
            return Err(Denied::BodyMismatch);
        }
        self.remember(auth.nonce, Instant::now())
    }

    fn remember(&self, nonce: [u8; NONCE_LEN], now: Instant) -> Result<(), Denied> {
        let mut nonces = self.nonces.lock().unwrap_or_else(PoisonError::into_inner);
        nonces.retain(|_, seen| now.saturating_duration_since(*seen) <= RETAIN);
        if nonces.contains_key(&nonce) {
            return Err(Denied::Replayed);
        }
        if nonces.len() >= MAX_NONCES {
            return Err(Denied::Busy);
        }
        nonces.insert(nonce, now);
        Ok(())
    }
}

fn unreadable(error: &axum::Error) -> StatusCode {
    let over_limit =
        std::error::Error::source(error).is_some_and(|source| source.is::<LengthLimitError>());
    if over_limit {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        StatusCode::BAD_REQUEST
    }
}

pub async fn require_signature(
    State(writes): State<Arc<SignedWrites>>,
    request: Request,
    next: Next,
) -> Response {
    if matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    ) {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(error) => return unreadable(&error).into_response(),
    };
    let header = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    let target = parts
        .uri
        .path_and_query()
        .map_or(parts.uri.path(), |target| target.as_str());
    let verdict = writes.authorize(
        &parts.method,
        target,
        header("authorization"),
        header("content-digest"),
        &bytes,
    );
    if let Err(denied) = verdict {
        return denied.into_response();
    }
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

#[cfg(test)]
mod tests;
