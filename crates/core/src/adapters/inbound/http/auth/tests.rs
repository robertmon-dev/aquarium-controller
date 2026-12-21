use request_signing::{digest, format_authorization, format_digest, sign, Authorization, Request};

use super::*;
use crate::adapters::inbound::http::clock::DeviceClock;
use crate::adapters::inbound::http::nonces::{NonceCache, BYTES, CAPACITY};

const CONTROL: &str = "control-key";
const READ: &str = "read-key";
const BOOT: [u8; 8] = [9; 8];
const TARGET: &str = "/api/telemetry";

fn authenticator() -> Authenticator {
    Authenticator::new(
        CONTROL,
        READ,
        DeviceClock::new(BOOT),
        NonceCache::new(vec![0; BYTES].into_boxed_slice()),
        |out| out.fill(7),
    )
}

fn decide(
    auth: &Authenticator,
    key: &str,
    method: &str,
    boot: [u8; 8],
    ts: u32,
    nonce: u8,
) -> Verdict {
    let request = Request {
        method,
        target: TARGET,
        boot,
        ts,
        nonce: [nonce; 16],
        digest: digest(b""),
    };
    let header = format_authorization(&Authorization {
        boot,
        ts,
        nonce: request.nonce,
        sig: sign(key.as_bytes(), &request),
    });
    auth.decide(
        method,
        TARGET,
        Some(&header),
        Some(&format_digest(&request.digest)),
    )
}

#[test]
fn the_control_key_may_write() {
    let verdict = decide(&authenticator(), CONTROL, "PUT", BOOT, 0, 1);
    assert!(matches!(verdict, Verdict::Allowed(v) if v.scope == Scope::Control));
}

#[test]
fn the_read_key_may_read() {
    let verdict = decide(&authenticator(), READ, "GET", BOOT, 0, 1);
    assert!(matches!(verdict, Verdict::Allowed(v) if v.scope == Scope::Read));
}

#[test]
fn the_read_key_may_not_write() {
    let verdict = decide(&authenticator(), READ, "PUT", BOOT, 0, 1);
    assert!(matches!(verdict, Verdict::Refused(_, Refusal::Forbidden)));
}

#[test]
fn an_unknown_key_is_unauthorized() {
    let verdict = decide(&authenticator(), "nope", "GET", BOOT, 0, 1);
    assert!(matches!(
        verdict,
        Verdict::Rejected(Rejection::Unauthorized)
    ));
}

#[test]
fn missing_headers_are_unauthorized() {
    let auth = authenticator();
    assert!(matches!(
        auth.decide("GET", TARGET, None, None),
        Verdict::Rejected(Rejection::Unauthorized)
    ));
}

#[test]
fn a_signature_over_another_target_is_unauthorized() {
    let auth = authenticator();
    let request = Request {
        method: "GET",
        target: "/api/health",
        boot: BOOT,
        ts: 0,
        nonce: [1; 16],
        digest: digest(b""),
    };
    let header = format_authorization(&Authorization {
        boot: BOOT,
        ts: 0,
        nonce: [1; 16],
        sig: sign(CONTROL.as_bytes(), &request),
    });
    let verdict = auth.decide(
        "GET",
        TARGET,
        Some(&header),
        Some(&format_digest(&request.digest)),
    );
    assert!(matches!(
        verdict,
        Verdict::Rejected(Rejection::Unauthorized)
    ));
}

#[test]
fn another_boot_or_an_old_timestamp_is_stale() {
    let auth = authenticator();
    assert!(matches!(
        decide(&auth, CONTROL, "GET", [0; 8], 0, 1),
        Verdict::Rejected(Rejection::Stale)
    ));
    assert!(matches!(
        decide(&auth, CONTROL, "GET", BOOT, 31, 2),
        Verdict::Rejected(Rejection::Stale)
    ));
}

#[test]
fn a_replayed_nonce_is_unauthorized() {
    let auth = authenticator();
    assert!(matches!(
        decide(&auth, CONTROL, "GET", BOOT, 0, 1),
        Verdict::Allowed(_)
    ));
    assert!(matches!(
        decide(&auth, CONTROL, "GET", BOOT, 0, 1),
        Verdict::Rejected(Rejection::Unauthorized)
    ));
}

#[test]
fn a_full_nonce_cache_answers_busy() {
    let auth = authenticator();
    for seed in 0..CAPACITY as u32 {
        let mut nonce = [0xee; 16];
        nonce[..4].copy_from_slice(&seed.to_be_bytes());
        auth.nonces.borrow_mut().insert(&nonce, 0).expect("room");
    }
    assert!(matches!(
        decide(&auth, CONTROL, "GET", BOOT, 0, 1),
        Verdict::Refused(_, Refusal::Busy)
    ));
}
