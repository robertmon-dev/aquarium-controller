use crate::hex::{decode_hex, encode_hex};
use crate::{BOOT_LEN, NONCE_LEN, SCHEME};

const DIGEST_PREFIX: &str = "sha-256=";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Authorization {
    pub boot: [u8; BOOT_LEN],
    pub ts: u32,
    pub nonce: [u8; NONCE_LEN],
    pub sig: [u8; 32],
}

pub fn format_authorization(auth: &Authorization) -> String {
    format!(
        "{SCHEME} boot={}, ts={}, nonce={}, sig={}",
        encode_hex(&auth.boot),
        auth.ts,
        encode_hex(&auth.nonce),
        encode_hex(&auth.sig)
    )
}

fn parse_decimal(value: &str) -> Option<u32> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

pub fn parse_authorization(header: &str) -> Option<Authorization> {
    let params = header.strip_prefix(SCHEME)?.strip_prefix(' ')?;
    let (mut boot, mut ts, mut nonce, mut sig) = (None, None, None, None);
    for pair in params.split(',') {
        let (name, value) = pair.trim().split_once('=')?;
        let repeated = match name {
            "boot" => boot.replace(decode_hex(value)?).is_some(),
            "ts" => ts.replace(parse_decimal(value)?).is_some(),
            "nonce" => nonce.replace(decode_hex(value)?).is_some(),
            "sig" => sig.replace(decode_hex(value)?).is_some(),
            _ => return None,
        };
        if repeated {
            return None;
        }
    }
    Some(Authorization {
        boot: boot?,
        ts: ts?,
        nonce: nonce?,
        sig: sig?,
    })
}

pub fn format_digest(digest: &[u8; 32]) -> String {
    format!("{DIGEST_PREFIX}{}", encode_hex(digest))
}

pub fn parse_digest(header: &str) -> Option<[u8; 32]> {
    decode_hex(header.trim().strip_prefix(DIGEST_PREFIX)?)
}
