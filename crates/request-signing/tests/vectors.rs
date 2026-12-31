use request_signing::{
    canonical, decode_hex, digest, encode_hex, event_aad, format_authorization, format_digest,
    open_event, open_response, parse_authorization, parse_digest, response_aad, response_key,
    seal_frame, sign, verify, Authorization, Request, SEAL_NONCE_LEN, TAG_LEN,
};
use serde_json::Value;

fn vectors() -> Value {
    serde_json::from_str(include_str!("vectors.json")).expect("vectors.json parses")
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().expect(field)
}

fn request(v: &Value) -> Request<'_> {
    Request {
        method: text(v, "method"),
        target: text(v, "target"),
        boot: decode_hex(text(v, "boot")).expect("boot"),
        ts: u32::try_from(v["ts"].as_u64().expect("ts")).expect("ts fits"),
        nonce: decode_hex(text(v, "nonce")).expect("nonce"),
        digest: digest(text(v, "body").as_bytes()),
    }
}

#[test]
fn the_body_digest_matches_the_vector() {
    let v = vectors();
    assert_eq!(
        encode_hex(&digest(text(&v, "body").as_bytes())),
        text(&v, "digest")
    );
}

#[test]
fn the_canonical_string_matches_the_vector() {
    let v = vectors();
    assert_eq!(canonical(&request(&v)), text(&v, "canonical"));
}

#[test]
fn the_signature_matches_the_vector() {
    let v = vectors();
    let key = text(&v, "key").as_bytes();
    assert_eq!(encode_hex(&sign(key, &request(&v))), text(&v, "sig"));
}

#[test]
fn verify_accepts_the_vector_and_rejects_any_change() {
    let v = vectors();
    let key = text(&v, "key").as_bytes();
    let sig: [u8; 32] = decode_hex(text(&v, "sig")).expect("sig");
    let good = request(&v);
    assert!(verify(key, &good, &sig));
    assert!(!verify(b"another-key", &good, &sig));
    assert!(!verify(
        key,
        &Request {
            method: "GET",
            ..good
        },
        &sig
    ));
    assert!(!verify(
        key,
        &Request {
            target: "/api/telemetry",
            ..good
        },
        &sig
    ));
    assert!(!verify(key, &Request { ts: 43, ..good }, &sig));
    assert!(!verify(
        key,
        &Request {
            boot: [9; 8],
            ..good
        },
        &sig
    ));
    assert!(!verify(
        key,
        &Request {
            nonce: [9; 16],
            ..good
        },
        &sig
    ));
    assert!(!verify(
        key,
        &Request {
            digest: digest(b"{}"),
            ..good
        },
        &sig
    ));
}

#[test]
fn hex_decoding_is_strict() {
    assert_eq!(decode_hex::<2>("0aff"), Some([0x0a, 0xff]));
    assert_eq!(decode_hex::<2>("0AFF"), None);
    assert_eq!(decode_hex::<2>("0af"), None);
    assert_eq!(decode_hex::<2>("0afg"), None);
}

#[test]
fn the_authorization_header_matches_the_vector() {
    let v = vectors();
    let auth = Authorization {
        boot: decode_hex(text(&v, "boot")).expect("boot"),
        ts: 42,
        nonce: decode_hex(text(&v, "nonce")).expect("nonce"),
        sig: decode_hex(text(&v, "sig")).expect("sig"),
    };
    assert_eq!(format_authorization(&auth), text(&v, "authorization"));
    assert_eq!(parse_authorization(text(&v, "authorization")), Some(auth));
}

#[test]
fn the_digest_header_matches_the_vector() {
    let v = vectors();
    let digest = digest(text(&v, "body").as_bytes());
    assert_eq!(format_digest(&digest), text(&v, "content_digest"));
    assert_eq!(parse_digest(text(&v, "content_digest")), Some(digest));
}

#[test]
fn malformed_authorization_headers_are_refused() {
    let v = vectors();
    let good = text(&v, "authorization");
    for bad in [
        "",
        "Bearer abc",
        &good.replacen("AQ1 ", "AQ2 ", 1),
        &good.replacen("ts=42", "ts=-1", 1),
        &good.replacen("ts=42", "ts=+42", 1),
        &good.replacen("ts=42", "ts=42, ts=43", 1),
        &good.replacen(", sig=", ", tag=", 1),
        &format!("{good}, extra=1"),
        &good.replacen("boot=0001020304050607", "boot=00010203", 1),
    ] {
        assert_eq!(parse_authorization(bad), None, "accepted: {bad}");
    }
}

fn hex_bytes(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).expect("ascii"), 16).expect("hex"))
        .collect()
}

#[test]
fn the_response_key_matches_the_vector() {
    let v = vectors();
    let key = response_key(text(&v, "key").as_bytes());
    assert_eq!(encode_hex(key.as_bytes()), text(&v, "response_key"));
}

#[test]
fn a_sealed_response_matches_the_vector_and_opens() {
    let v = vectors();
    let key = response_key(text(&v, "key").as_bytes());
    let nonce: [u8; 16] = decode_hex(text(&v, "nonce")).expect("nonce");
    let seal_nonce: [u8; SEAL_NONCE_LEN] =
        decode_hex(text(&v["response"], "seal_nonce")).expect("seal nonce");
    let body = text(&v["response"], "body").as_bytes();

    let mut frame = vec![0u8; SEAL_NONCE_LEN + 2 + body.len() + TAG_LEN];
    frame[SEAL_NONCE_LEN..SEAL_NONCE_LEN + 2].copy_from_slice(&200u16.to_be_bytes());
    frame[SEAL_NONCE_LEN + 2..SEAL_NONCE_LEN + 2 + body.len()].copy_from_slice(body);
    let sealed_len = seal_frame(
        &key,
        seal_nonce,
        &response_aad(&nonce),
        &mut frame,
        2 + body.len(),
    )
    .expect("room for the tag");

    assert_eq!(
        encode_hex(&frame[..sealed_len]),
        text(&v["response"], "sealed")
    );
    assert_eq!(
        open_response(&key, &nonce, &frame[..sealed_len]),
        Some((200, body.to_vec()))
    );
}

#[test]
fn a_sealed_response_does_not_open_for_another_request_or_after_tampering() {
    let v = vectors();
    let key = response_key(text(&v, "key").as_bytes());
    let nonce: [u8; 16] = decode_hex(text(&v, "nonce")).expect("nonce");
    let sealed = hex_bytes(text(&v["response"], "sealed"));

    assert_eq!(open_response(&key, &[7; 16], &sealed), None);
    assert_eq!(
        open_response(&response_key(b"other"), &nonce, &sealed),
        None
    );
    for index in [0, SEAL_NONCE_LEN, SEAL_NONCE_LEN + 1, sealed.len() - 1] {
        let mut tampered = sealed.clone();
        tampered[index] ^= 1;
        assert_eq!(open_response(&key, &nonce, &tampered), None, "byte {index}");
    }
    assert_eq!(open_response(&key, &nonce, &sealed[..TAG_LEN]), None);
}

#[test]
fn a_sealed_event_matches_the_vector_and_is_bound_to_its_sequence() {
    let v = vectors();
    let key = response_key(text(&v, "key").as_bytes());
    let nonce: [u8; 16] = decode_hex(text(&v, "nonce")).expect("nonce");
    let seal_nonce: [u8; SEAL_NONCE_LEN] =
        decode_hex(text(&v["event"], "seal_nonce")).expect("seal nonce");
    let data = text(&v["event"], "data").as_bytes();

    let mut frame = vec![0u8; SEAL_NONCE_LEN + data.len() + TAG_LEN];
    frame[SEAL_NONCE_LEN..SEAL_NONCE_LEN + data.len()].copy_from_slice(data);
    let sealed_len = seal_frame(
        &key,
        seal_nonce,
        &event_aad(&nonce, 3),
        &mut frame,
        data.len(),
    )
    .expect("room for the tag");

    assert_eq!(
        encode_hex(&frame[..sealed_len]),
        text(&v["event"], "sealed")
    );
    assert_eq!(
        open_event(&key, &nonce, 3, &frame[..sealed_len]),
        Some(data.to_vec())
    );
    assert_eq!(open_event(&key, &nonce, 4, &frame[..sealed_len]), None);
}

#[test]
fn sealing_refuses_a_frame_without_room_for_the_tag() {
    let key = response_key(b"k");
    let mut frame = vec![0u8; SEAL_NONCE_LEN + 4 + TAG_LEN - 1];
    assert_eq!(
        seal_frame(&key, [0; SEAL_NONCE_LEN], b"", &mut frame, 4),
        None
    );
}

#[test]
fn a_get_with_a_query_and_no_body_matches_its_vector() {
    let v = vectors();
    let key = text(&v, "key").as_bytes();
    let get = &v["get"];
    let request = request(get);
    assert_eq!(encode_hex(&request.digest), text(get, "digest"));
    assert_eq!(canonical(&request), text(get, "canonical"));
    assert_eq!(encode_hex(&sign(key, &request)), text(get, "sig"));
    assert_eq!(format_digest(&request.digest), text(get, "content_digest"));
    let auth = parse_authorization(text(get, "authorization")).expect("parses");
    assert_eq!(auth.ts, u32::MAX);
    assert_eq!(format_authorization(&auth), text(get, "authorization"));
}

#[test]
fn a_status_only_response_matches_its_vector() {
    let v = vectors();
    let key = response_key(text(&v, "key").as_bytes());
    let get = &v["get"];
    let nonce: [u8; 16] = decode_hex(text(get, "nonce")).expect("nonce");
    let seal_nonce: [u8; SEAL_NONCE_LEN] =
        decode_hex(text(&get["response"], "seal_nonce")).expect("seal nonce");
    let status = u16::try_from(get["response"]["status"].as_u64().expect("status")).expect("u16");

    let mut frame = vec![0u8; SEAL_NONCE_LEN + 2 + TAG_LEN];
    frame[SEAL_NONCE_LEN..SEAL_NONCE_LEN + 2].copy_from_slice(&status.to_be_bytes());
    let sealed_len =
        seal_frame(&key, seal_nonce, &response_aad(&nonce), &mut frame, 2).expect("room");

    assert_eq!(
        encode_hex(&frame[..sealed_len]),
        text(&get["response"], "sealed")
    );
    assert_eq!(
        open_response(&key, &nonce, &frame[..sealed_len]),
        Some((status, Vec::new()))
    );
}

#[test]
fn an_empty_key_never_verifies() {
    let v = vectors();
    let request = request(&v);
    let sig = sign(b"", &request);
    assert!(!verify(b"", &request, &sig));
}

#[test]
fn malformed_digest_headers_are_refused() {
    let v = vectors();
    let good = text(&v, "content_digest");
    for bad in [
        "",
        &good["sha-256=".len()..],
        &good.to_uppercase(),
        &good.replacen("sha-256=", "sha-512=", 1),
        &format!("{good}00"),
        &good[..good.len() - 2],
    ] {
        assert_eq!(parse_digest(bad), None, "accepted: {bad}");
    }
}

#[test]
fn incomplete_authorization_headers_are_refused() {
    let v = vectors();
    let good = text(&v, "authorization");
    let without_sig = &good[..good.find(", sig=").expect("sig")];
    for bad in [
        without_sig,
        &format!("{good},"),
        &good.replacen("ts=42", "ts=", 1),
        &good.replacen("ts=42", "ts=4294967296", 1),
        &good.replacen("sig=05bb", "sig=05BB", 1),
    ] {
        assert_eq!(parse_authorization(bad), None, "accepted: {bad}");
    }
}

#[test]
fn response_and_event_frames_do_not_open_as_each_other() {
    let v = vectors();
    let key = response_key(text(&v, "key").as_bytes());
    let nonce: [u8; 16] = decode_hex(text(&v, "nonce")).expect("nonce");
    let response = hex_bytes(text(&v["response"], "sealed"));
    let event = hex_bytes(text(&v["event"], "sealed"));
    assert_eq!(open_event(&key, &nonce, 3, &response), None);
    assert_eq!(open_response(&key, &nonce, &event), None);
}

#[test]
fn a_response_shorter_than_its_status_does_not_open() {
    let key = response_key(b"k");
    let nonce = [5u8; 16];
    let mut frame = vec![0u8; SEAL_NONCE_LEN + 1 + TAG_LEN];
    let sealed_len = seal_frame(
        &key,
        [1; SEAL_NONCE_LEN],
        &response_aad(&nonce),
        &mut frame,
        1,
    )
    .expect("room");
    assert_eq!(open_response(&key, &nonce, &frame[..sealed_len]), None);
}
