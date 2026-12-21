use std::borrow::Cow;
use std::cell::RefCell;

use picoserve::request::RequestParts;
use picoserve::response::StatusCode;
use request_signing::{
    parse_authorization, parse_digest, response_key, verify, Request, ResponseKey,
};

use crate::adapters::inbound::http::clock::DeviceClock;
use crate::adapters::inbound::http::context::{Scope, VerifiedRequest};
use crate::adapters::inbound::http::nonces::{NonceCache, NonceRejection};

pub const CLOCK_PATH: &str = "/api/auth/clock";
pub const EVENTS_PATH: &str = "/api/events";

pub enum Verdict {
    Allowed(VerifiedRequest),
    Refused(VerifiedRequest, Refusal),
    Rejected(Rejection),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Forbidden,
    Busy,
    Stale,
    Replayed,
}

impl Refusal {
    pub fn status(self) -> StatusCode {
        match self {
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::Busy => StatusCode::SERVICE_UNAVAILABLE,
            Self::Stale | Self::Replayed => StatusCode::UNAUTHORIZED,
        }
    }

    pub fn body(self) -> &'static str {
        match self {
            Self::Forbidden => "this token may only read\n",
            Self::Busy => "too many requests in flight, retry\n",
            Self::Stale => "stale\n",
            Self::Replayed => "replayed\n",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rejection;

impl Rejection {
    pub fn body(self) -> &'static str {
        "unauthorized\n"
    }
}

struct Key {
    secret: &'static [u8],
    response: ResponseKey,
    scope: Scope,
}

impl Key {
    fn new(secret: &'static str, scope: Scope) -> Self {
        Self {
            secret: secret.as_bytes(),
            response: response_key(secret.as_bytes()),
            scope,
        }
    }
}

pub struct Authenticator {
    keys: [Key; 2],
    clock: DeviceClock,
    nonces: RefCell<NonceCache>,
    fill_random: fn(&mut [u8]),
}

impl Authenticator {
    pub fn new(
        control: &'static str,
        read: &'static str,
        clock: DeviceClock,
        nonces: NonceCache,
        fill_random: fn(&mut [u8]),
    ) -> Self {
        Self {
            keys: [
                Key::new(control, Scope::Control),
                Key::new(read, Scope::Read),
            ],
            clock,
            nonces: RefCell::new(nonces),
            fill_random,
        }
    }

    pub fn check(&self, parts: &RequestParts<'_>) -> Verdict {
        let header = |name: &str| {
            parts
                .headers()
                .get(name)
                .and_then(|value| value.as_str().ok())
        };
        let path = parts.path().encoded();
        let target: Cow<'_, str> = match parts.query() {
            Some(query) => Cow::Owned(format!("{path}?{}", query.0)),
            None => Cow::Borrowed(path),
        };
        self.decide(
            parts.method(),
            &target,
            header("Authorization"),
            header("Content-Digest"),
        )
    }

    pub fn decide(
        &self,
        method: &str,
        target: &str,
        authorization: Option<&str>,
        content_digest: Option<&str>,
    ) -> Verdict {
        let (Some(auth), Some(digest)) = (
            authorization.and_then(parse_authorization),
            content_digest.and_then(parse_digest),
        ) else {
            return Verdict::Rejected(Rejection);
        };
        let request = Request {
            method,
            target,
            boot: auth.boot,
            ts: auth.ts,
            nonce: auth.nonce,
            digest,
        };
        let Some(key) = self
            .keys
            .iter()
            .find(|key| verify(key.secret, &request, &auth.sig))
        else {
            return Verdict::Rejected(Rejection);
        };
        let verified = VerifiedRequest {
            scope: key.scope,
            nonce: auth.nonce,
            digest,
            response_key: key.response,
            fill_random: self.fill_random,
        };
        if !self.clock.is_fresh(&auth.boot, auth.ts) {
            return Verdict::Refused(verified, Refusal::Stale);
        }
        match self
            .nonces
            .borrow_mut()
            .insert(&auth.nonce, self.clock.now())
        {
            Ok(()) => {}
            Err(NonceRejection::Replayed) => return Verdict::Refused(verified, Refusal::Replayed),
            Err(NonceRejection::Full) => return Verdict::Refused(verified, Refusal::Busy),
        }
        if key.scope == Scope::Read && method != "GET" {
            return Verdict::Refused(verified, Refusal::Forbidden);
        }
        Verdict::Allowed(verified)
    }
}

#[cfg(test)]
mod tests;
