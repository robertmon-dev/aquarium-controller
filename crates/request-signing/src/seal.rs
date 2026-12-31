use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce, Tag};
use hkdf::Hkdf;
use sha2::Sha256;

use crate::NONCE_LEN;

pub const SEAL_NONCE_LEN: usize = 12;
pub const TAG_LEN: usize = 16;

const RESPONSE_INFO: &[u8] = b"AQ1 response";
const RESPONSE_PREFIX: &[u8; 13] = b"AQ1 response\n";
const EVENT_PREFIX: &[u8; 10] = b"AQ1 event\n";

pub const RESPONSE_AAD_LEN: usize = RESPONSE_PREFIX.len() + NONCE_LEN;
pub const EVENT_AAD_LEN: usize = EVENT_PREFIX.len() + NONCE_LEN + 4;

#[derive(Clone, Copy)]
pub struct ResponseKey([u8; 32]);

impl ResponseKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    fn cipher(&self) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new(Key::from_slice(&self.0))
    }
}

impl core::fmt::Debug for ResponseKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("ResponseKey(..)")
    }
}

pub fn response_key(key: &[u8]) -> ResponseKey {
    let mut okm = [0u8; 32];
    Hkdf::<Sha256>::new(None, key)
        .expand(RESPONSE_INFO, &mut okm)
        .expect("32 bytes is a valid HKDF-SHA256 output length");
    ResponseKey(okm)
}

pub fn response_aad(request_nonce: &[u8; NONCE_LEN]) -> [u8; RESPONSE_AAD_LEN] {
    let mut aad = [0u8; RESPONSE_AAD_LEN];
    aad[..RESPONSE_PREFIX.len()].copy_from_slice(RESPONSE_PREFIX);
    aad[RESPONSE_PREFIX.len()..].copy_from_slice(request_nonce);
    aad
}

pub fn event_aad(request_nonce: &[u8; NONCE_LEN], seq: u32) -> [u8; EVENT_AAD_LEN] {
    let mut aad = [0u8; EVENT_AAD_LEN];
    let nonce_end = EVENT_PREFIX.len() + NONCE_LEN;
    aad[..EVENT_PREFIX.len()].copy_from_slice(EVENT_PREFIX);
    aad[EVENT_PREFIX.len()..nonce_end].copy_from_slice(request_nonce);
    aad[nonce_end..].copy_from_slice(&seq.to_be_bytes());
    aad
}

pub fn seal_frame(
    key: &ResponseKey,
    seal_nonce: [u8; SEAL_NONCE_LEN],
    aad: &[u8],
    frame: &mut [u8],
    plaintext_len: usize,
) -> Option<usize> {
    let sealed_len = plaintext_len.checked_add(SEAL_NONCE_LEN + TAG_LEN)?;
    if frame.len() < sealed_len {
        return None;
    }
    frame[..SEAL_NONCE_LEN].copy_from_slice(&seal_nonce);
    let (body, tag_slot) = frame[SEAL_NONCE_LEN..sealed_len].split_at_mut(plaintext_len);
    let tag = key
        .cipher()
        .encrypt_in_place_detached(Nonce::from_slice(&seal_nonce), aad, body)
        .ok()?;
    tag_slot.copy_from_slice(&tag);
    Some(sealed_len)
}

pub fn open_frame(key: &ResponseKey, aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < SEAL_NONCE_LEN + TAG_LEN {
        return None;
    }
    let (nonce, rest) = sealed.split_at(SEAL_NONCE_LEN);
    let (body, tag) = rest.split_at(rest.len() - TAG_LEN);
    let mut plain = body.to_vec();
    key.cipher()
        .decrypt_in_place_detached(
            Nonce::from_slice(nonce),
            aad,
            &mut plain,
            Tag::from_slice(tag),
        )
        .ok()?;
    Some(plain)
}

pub fn open_response(
    key: &ResponseKey,
    request_nonce: &[u8; NONCE_LEN],
    sealed: &[u8],
) -> Option<(u16, Vec<u8>)> {
    let plain = open_frame(key, &response_aad(request_nonce), sealed)?;
    let (status, body) = plain.split_first_chunk::<2>()?;
    Some((u16::from_be_bytes(*status), body.to_vec()))
}

pub fn open_event(
    key: &ResponseKey,
    request_nonce: &[u8; NONCE_LEN],
    seq: u32,
    sealed: &[u8],
) -> Option<Vec<u8>> {
    open_frame(key, &event_aad(request_nonce, seq), sealed)
}
