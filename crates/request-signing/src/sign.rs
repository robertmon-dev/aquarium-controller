use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

use crate::hex::hex_into;
use crate::{BOOT_LEN, NONCE_LEN, SCHEME};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request<'a> {
    pub method: &'a str,
    pub target: &'a str,
    pub boot: [u8; BOOT_LEN],
    pub ts: u32,
    pub nonce: [u8; NONCE_LEN],
    pub digest: [u8; 32],
}

pub fn digest(body: &[u8]) -> [u8; 32] {
    Sha256::digest(body).into()
}

pub fn canonical(request: &Request<'_>) -> String {
    let mut out = Vec::new();
    feed(request, |part| out.extend_from_slice(part));
    String::from_utf8_lossy(&out).into_owned()
}

pub fn sign(key: &[u8], request: &Request<'_>) -> [u8; 32] {
    mac(key, request).finalize().into_bytes().into()
}

pub fn verify(key: &[u8], request: &Request<'_>, sig: &[u8; 32]) -> bool {
    !key.is_empty() && mac(key, request).verify_slice(sig).is_ok()
}

fn mac(key: &[u8], request: &Request<'_>) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(key).expect("HMAC takes keys of any length");
    feed(request, |part| mac.update(part));
    mac
}

fn feed(request: &Request<'_>, mut sink: impl FnMut(&[u8])) {
    let mut hex = [0u8; 64];
    let mut digits = [0u8; 10];
    sink(SCHEME.as_bytes());
    sink(b"\n");
    sink(request.method.as_bytes());
    sink(b"\n");
    sink(request.target.as_bytes());
    sink(b"\n");
    sink(hex_into(&request.boot, &mut hex));
    sink(b"\n");
    sink(decimal(request.ts, &mut digits));
    sink(b"\n");
    sink(hex_into(&request.nonce, &mut hex));
    sink(b"\n");
    sink(hex_into(&request.digest, &mut hex));
}

fn decimal(mut value: u32, out: &mut [u8; 10]) -> &[u8] {
    let mut start = out.len();
    loop {
        start -= 1;
        out[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            return &out[start..];
        }
    }
}
